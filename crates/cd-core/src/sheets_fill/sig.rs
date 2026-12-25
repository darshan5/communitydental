//! How a sheet signature is stored (24.3's SignatureBox in its default mode): the points as "x,y;x,y" (a pen lift is
//! 0,0), encrypted with AES-128 in CBC mode with a zero IV and PKCS7 padding, keyed by the MD5 of the signed text,
//! then Base64. The field value is "0" (drawn here, not on a Topaz pad) followed by that text.
use base64::{engine::general_purpose::STANDARD, Engine};
use md5::{Digest, Md5};

const SBOX: [u8; 256] = {
    let mut s = [0u8; 256];
    let (mut p, mut q): (u8, u8) = (1, 1);
    loop {
        // p * 3 in GF(2^8)
        p = p ^ (p << 1) ^ if p & 0x80 != 0 { 0x1B } else { 0 };
        // q / 3
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        s[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    s[0] = 0x63;
    s
};

const INV: [u8; 256] = {
    let mut v = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        v[SBOX[i] as usize] = i as u8;
        i += 1;
    }
    v
};

fn xt(b: u8) -> u8 {
    (b << 1) ^ if b & 0x80 != 0 { 0x1B } else { 0 }
}

fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        a = xt(a);
        b >>= 1;
    }
    r
}

fn expand(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut w = [[0u8; 4]; 44];
    for i in 0..4 {
        w[i].copy_from_slice(&key[i * 4..i * 4 + 4]);
    }
    let mut rcon = 1u8;
    for i in 4..44 {
        let mut t = w[i - 1];
        if i % 4 == 0 {
            t = [SBOX[t[1] as usize] ^ rcon, SBOX[t[2] as usize], SBOX[t[3] as usize], SBOX[t[0] as usize]];
            rcon = xt(rcon);
        }
        for j in 0..4 {
            w[i][j] = w[i - 4][j] ^ t[j];
        }
    }
    let mut k = [[0u8; 16]; 11];
    for r in 0..11 {
        for c in 0..4 {
            k[r][c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
        }
    }
    k
}

fn add(s: &mut [u8; 16], k: &[u8; 16]) {
    for i in 0..16 {
        s[i] ^= k[i];
    }
}

fn shift(s: &mut [u8; 16], inverse: bool) {
    let o = *s;
    for c in 0..4 {
        for r in 0..4 {
            let from = if inverse { (c + 4 - r) % 4 } else { (c + r) % 4 };
            s[c * 4 + r] = o[from * 4 + r];
        }
    }
}

fn mix(s: &mut [u8; 16], m: [u8; 4]) {
    for c in 0..4 {
        let a = [s[c * 4], s[c * 4 + 1], s[c * 4 + 2], s[c * 4 + 3]];
        for r in 0..4 {
            s[c * 4 + r] = mul(a[0], m[(4 - r) % 4]) ^ mul(a[1], m[(5 - r) % 4]) ^ mul(a[2], m[(6 - r) % 4]) ^ mul(a[3], m[(7 - r) % 4]);
        }
    }
}

fn encrypt_block(k: &[[u8; 16]; 11], s: &mut [u8; 16]) {
    add(s, &k[0]);
    for r in 1..11 {
        for b in s.iter_mut() {
            *b = SBOX[*b as usize];
        }
        shift(s, false);
        if r != 10 {
            mix(s, [2, 3, 1, 1]);
        }
        add(s, &k[r]);
    }
}

fn decrypt_block(k: &[[u8; 16]; 11], s: &mut [u8; 16]) {
    add(s, &k[10]);
    for r in (0..10).rev() {
        shift(s, true);
        for b in s.iter_mut() {
            *b = INV[*b as usize];
        }
        add(s, &k[r]);
        if r != 0 {
            mix(s, [14, 11, 13, 9]);
        }
    }
}

fn key(key_data: &str) -> [[u8; 16]; 11] {
    let h: [u8; 16] = Md5::digest(key_data.as_bytes()).into();
    expand(&h)
}

/// AES-128-CBC with PKCS7 padding and a zero IV under a raw 16-byte key, base 64 (MiscUtils.Encrypt's scheme).
pub(crate) fn aes_cbc_encrypt(raw_key: &[u8; 16], data: &[u8]) -> String {
    let k = expand(raw_key);
    let mut data = data.to_vec();
    let pad = 16 - data.len() % 16;
    data.extend(std::iter::repeat_n(pad as u8, pad));
    let mut prev = [0u8; 16];
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut b = [0u8; 16];
        for i in 0..16 {
            b[i] = chunk[i] ^ prev[i];
        }
        encrypt_block(&k, &mut b);
        out.extend_from_slice(&b);
        prev = b;
    }
    STANDARD.encode(out)
}

/// The reverse of `aes_cbc_encrypt`: None when the text isn't base 64, whole blocks, valid padding and UTF-8.
pub(crate) fn aes_cbc_decrypt(raw_key: &[u8; 16], text: &str) -> Option<String> {
    let bytes = STANDARD.decode(text).ok()?;
    if bytes.is_empty() || bytes.len() % 16 != 0 {
        return None;
    }
    let k = expand(raw_key);
    let mut prev = [0u8; 16];
    let mut out = Vec::with_capacity(bytes.len());
    for chunk in bytes.chunks(16) {
        let mut b = [0u8; 16];
        b.copy_from_slice(chunk);
        let c = b;
        decrypt_block(&k, &mut b);
        for i in 0..16 {
            out.push(b[i] ^ prev[i]);
        }
        prev = c;
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|&x| x as usize != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    String::from_utf8(out).ok()
}

/// SigBox.EncryptSigString with the MD5 of the key data (SetAutoKeyData). Blank points give "".
pub fn encrypt(key_data: &str, points: &str) -> String {
    if points.trim().is_empty() {
        return String::new();
    }
    let k = key(key_data);
    let mut data = points.as_bytes().to_vec();
    let pad = 16 - data.len() % 16;
    data.extend(std::iter::repeat_n(pad as u8, pad));
    let mut prev = [0u8; 16];
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut b = [0u8; 16];
        for i in 0..16 {
            b[i] = chunk[i] ^ prev[i];
        }
        encrypt_block(&k, &mut b);
        out.extend_from_slice(&b);
        prev = b;
    }
    STANDARD.encode(out)
}

/// SignatureBox.SetSigString: the points, or None when the text doesn't decrypt with this key (the signature is
/// invalid because something it signed changed).
pub fn decrypt(key_data: &str, sig: &str) -> Option<String> {
    let bytes = STANDARD.decode(sig).ok()?;
    if bytes.is_empty() || bytes.len() % 16 != 0 {
        return None;
    }
    let k = key(key_data);
    let mut prev = [0u8; 16];
    let mut out = Vec::with_capacity(bytes.len());
    for chunk in bytes.chunks(16) {
        let mut b = [0u8; 16];
        b.copy_from_slice(chunk);
        let c = b;
        decrypt_block(&k, &mut b);
        for i in 0..16 {
            out.push(b[i] ^ prev[i]);
        }
        prev = c;
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|&x| x as usize != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    let text = String::from_utf8(out).ok()?;
    // Every pair must read as numbers, as SetSigString's Convert.ToSingle requires.
    let ok = text.split(';').all(|p| {
        let mut it = p.split(',');
        matches!((it.next().map(|x| x.parse::<f32>()), it.next().map(|y| y.parse::<f32>()), it.next()), (Some(Ok(_)), Some(Ok(_)), None))
    });
    ok.then_some(text)
}

/// TreatPlans/PayPlans/OrthoCharts.GetHashStringForSignature: Encoding.ASCII.GetString of the MD5 of the text's
/// UTF-8 bytes, so every byte above 127 reads as '?'. The result is 16 ASCII characters.
pub fn hash_string(text: &str) -> String {
    let h: [u8; 16] = Md5::digest(text.as_bytes()).into();
    h.iter().map(|&b| if b < 0x80 { b as char } else { '?' }).collect()
}

/// Whether decrypted text reads as points, as SetSigString's Convert.ToSingle requires.
fn reads_as_points(text: &str) -> bool {
    text.split(';').all(|p| {
        let mut it = p.split(',');
        matches!((it.next().map(|x| x.parse::<f32>()), it.next().map(|y| y.parse::<f32>()), it.next()), (Some(Ok(_)), Some(Ok(_)), None))
    })
}

/// SignatureBox in key-string mode (SetKeyString, as the treatment plan, document and ortho chart boxes use it):
/// the key is the key text's UTF-8 bytes themselves, which must be 16 (24.3 throws otherwise; here it gives "").
/// Blank points give "".
pub fn encrypt_key_string(key_text: &str, points: &str) -> String {
    let Ok(k) = <[u8; 16]>::try_from(key_text.as_bytes()) else { return String::new() };
    if points.trim().is_empty() {
        return String::new();
    }
    aes_cbc_encrypt(&k, points.as_bytes())
}

/// SetSigString in key-string mode: the points, or None when the signature doesn't decrypt with this key.
pub fn decrypt_key_string(key_text: &str, sig: &str) -> Option<String> {
    let k = <[u8; 16]>::try_from(key_text.as_bytes()).ok()?;
    let text = aes_cbc_decrypt(&k, sig)?;
    reads_as_points(&text).then_some(text)
}

/// Single.ToString("0.#") as .NET Framework writes it: the float's 7 significant digits first (so 3.05f, stored as
/// 3.0499999523, reads as 3.05), then one decimal at most, rounded half away from zero (3.1).
pub fn num(v: f32) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    // 7 significant digits as d.dddddde±x.
    let e = format!("{:.6e}", v.abs() as f64);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: Vec<u8> = mant.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    // The value as an integer count of tenths, rounding the digit after the tenths half away from zero.
    let keep = exp + 2; // digits down to the tenths place
    let mut tenths: i64 = 0;
    for k in 0..keep.max(0) {
        tenths = tenths * 10 + *digits.get(k as usize).unwrap_or(&0) as i64;
    }
    let next = if keep < 0 { 0 } else { *digits.get(keep as usize).unwrap_or(&0) };
    if next >= 5 {
        tenths += 1;
    }
    if tenths == 0 {
        return "0".into();
    }
    let sign = if v < 0.0 { "-" } else { "" };
    if tenths % 10 == 0 { format!("{sign}{}", tenths / 10) } else { format!("{sign}{}.{}", tenths / 10, tenths % 10) }
}

/// The points as SignatureBox.GetSigString writes them; strokes are separated by a 0,0 pen lift after each.
pub fn points_text(strokes: &[Vec<(f32, f32)>]) -> String {
    let mut v = vec![];
    for s in strokes.iter().filter(|s| !s.is_empty()) {
        for (x, y) in s {
            v.push(format!("{},{}", num(*x), num(*y)));
        }
        v.push("0,0".into());
    }
    v.join(";")
}

/// The strokes of stored points (split at each 0,0 pen lift).
pub fn strokes(points: &str) -> Vec<Vec<(f32, f32)>> {
    let mut out = vec![vec![]];
    for p in points.split(';') {
        let mut it = p.split(',');
        let (Some(Ok(x)), Some(Ok(y))) = (it.next().map(|x| x.parse::<f32>()), it.next().map(|y| y.parse::<f32>())) else { continue };
        if x == 0.0 && y == 0.0 {
            out.push(vec![]);
        } else {
            out.last_mut().unwrap().push((x, y));
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_known_answer_and_round_trip() {
        // FIPS-197 appendix C.1.
        let k = expand(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        let mut b = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff];
        encrypt_block(&k, &mut b);
        assert_eq!(b, [0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4, 0xc5, 0x5a]);
        decrypt_block(&k, &mut b);
        assert_eq!(b[15], 0xff);
        let pts = points_text(&[vec![(10.0, 12.5), (11.25, 13.0)]]);
        assert_eq!(pts, "10,12.5;11.3,13;0,0");
        let e = encrypt("JohnSmith", &pts);
        assert_eq!(decrypt("JohnSmith", &e).as_deref(), Some(pts.as_str()));
        assert_eq!(decrypt("Changed", &e), None);
    }
}
