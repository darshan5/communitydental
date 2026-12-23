//! .NET Framework's List.Sort (ArraySortHelper.IntrospectiveSort), which is not stable: where 24.3 sorts rows its
//! comparer calls equal, this puts them in the same order it does.
use std::cmp::Ordering;

/// Sorts as List&lt;T&gt;.Sort(comparer) would, for a list grown by Add from empty (its array capacity is the next power
/// of two, at least 4, which sets the depth limit).
pub fn sort_by<T>(items: &mut [T], mut cmp: impl FnMut(&T, &T) -> Ordering) {
    let n = items.len();
    if n < 2 {
        return;
    }
    let capacity = n.next_power_of_two().max(4);
    let depth = 2 * floor_log2(capacity);
    intro_sort(items, 0, n as isize - 1, depth, &mut cmp);
}

fn floor_log2(mut n: usize) -> i32 {
    let mut r = 0;
    while n >= 1 {
        r += 1;
        n /= 2;
    }
    r
}

fn lt<T>(cmp: &mut impl FnMut(&T, &T) -> Ordering, a: &T, b: &T) -> bool {
    cmp(a, b) == Ordering::Less
}

fn swap_if_greater<T>(k: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering, a: isize, b: isize) {
    if a != b && cmp(&k[a as usize], &k[b as usize]) == Ordering::Greater {
        k.swap(a as usize, b as usize);
    }
}

fn intro_sort<T>(k: &mut [T], lo: isize, mut hi: isize, mut depth: i32, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    while hi > lo {
        let size = hi - lo + 1;
        if size <= 16 {
            if size == 1 {
                return;
            }
            if size == 2 {
                swap_if_greater(k, cmp, lo, hi);
                return;
            }
            if size == 3 {
                swap_if_greater(k, cmp, lo, hi - 1);
                swap_if_greater(k, cmp, lo, hi);
                swap_if_greater(k, cmp, hi - 1, hi);
                return;
            }
            insertion_sort(k, lo, hi, cmp);
            return;
        }
        if depth == 0 {
            heap_sort(k, lo, hi, cmp);
            return;
        }
        depth -= 1;
        let p = pick_pivot_and_partition(k, lo, hi, cmp);
        intro_sort(k, p + 1, hi, depth, cmp);
        hi = p - 1;
    }
}

fn pick_pivot_and_partition<T>(k: &mut [T], lo: isize, hi: isize, cmp: &mut impl FnMut(&T, &T) -> Ordering) -> isize {
    let middle = lo + ((hi - lo) >> 1);
    swap_if_greater(k, cmp, lo, middle);
    swap_if_greater(k, cmp, lo, hi);
    swap_if_greater(k, cmp, middle, hi);
    k.swap(middle as usize, (hi - 1) as usize);
    let pivot = (hi - 1) as usize;
    let (mut left, mut right) = (lo, hi - 1);
    while left < right {
        loop {
            left += 1;
            if !lt(cmp, &k[left as usize], &k[pivot]) {
                break;
            }
        }
        loop {
            right -= 1;
            if !lt(cmp, &k[pivot], &k[right as usize]) {
                break;
            }
        }
        if left >= right {
            break;
        }
        k.swap(left as usize, right as usize);
    }
    k.swap(left as usize, (hi - 1) as usize);
    left
}

fn insertion_sort<T>(k: &mut [T], lo: isize, hi: isize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    for i in lo..hi {
        let mut j = i;
        // t = keys[i+1]; shift greater ones right.
        while j >= lo && lt(cmp, &k[(i + 1) as usize], &k[j as usize]) {
            j -= 1;
        }
        // Rotate keys[j+1..=i+1] right by one, which places t at j+1.
        k[(j + 1) as usize..=(i + 1) as usize].rotate_right(1);
    }
}

fn heap_sort<T>(k: &mut [T], lo: isize, hi: isize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let n = hi - lo + 1;
    let mut i = n >> 1;
    while i >= 1 {
        down_heap(k, i, n, lo, cmp);
        i -= 1;
    }
    let mut i = n;
    while i > 1 {
        k.swap(lo as usize, (lo + i - 1) as usize);
        down_heap(k, 1, i - 1, lo, cmp);
        i -= 1;
    }
}

fn down_heap<T>(k: &mut [T], mut i: isize, n: isize, lo: isize, cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    // d = keys[lo+i-1]; it moves down by swaps, which leaves the same result as 24.3's hole-filling.
    while i <= n >> 1 {
        let mut child = 2 * i;
        if child < n && lt(cmp, &k[(lo + child - 1) as usize], &k[(lo + child) as usize]) {
            child += 1;
        }
        if !lt(cmp, &k[(lo + i - 1) as usize], &k[(lo + child - 1) as usize]) {
            break;
        }
        k.swap((lo + i - 1) as usize, (lo + child - 1) as usize);
        i = child;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_like_a_sort() {
        let mut v: Vec<i32> = (0..200).map(|i| (i * 7919) % 211).collect();
        sort_by(&mut v, |a, b| a.cmp(b));
        let mut w = v.clone();
        w.sort();
        assert_eq!(v, w);
    }

    /// Lists sorted by .NET Framework's List.Sort with a comparer that only looks at the key: the order of equal keys
    /// must come out the same.
    #[test]
    fn matches_dotnet_on_equal_keys() {
        let text = include_str!("dotnet_sort_cases.txt");
        let lines: Vec<&str> = text.lines().collect();
        let parse = |l: &str| -> Vec<(i32, i32)> { l.split(',').map(|x| { let (a, b) = x.split_once(':').unwrap(); (a.parse().unwrap(), b.parse().unwrap()) }).collect() };
        for pair in lines.chunks(2) {
            let mut v = parse(pair[0]);
            sort_by(&mut v, |a, b| a.0.cmp(&b.0));
            assert_eq!(v, parse(pair[1]), "case of {} items", v.len());
        }
    }

    #[test]
    fn equal_keys_keep_dotnet_order() {
        // Small lists use insertion sort, which keeps equal items in order.
        let mut v = vec![(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd')];
        sort_by(&mut v, |a, b| a.0.cmp(&b.0));
        assert_eq!(v, vec![(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c')]);
    }
}
