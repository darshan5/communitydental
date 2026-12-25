"""Generates crates/cd-model/src/generated/ from the original C# data layer.

    python -I tools/gen_model.py <folder of the C# business layer> crates/cd-model/src/generated [--match=<24.3 business layer>] [Old=New ...]

With --match, every enum 24.3 also has takes 24.3's numbering: this program shares databases with 24.3 workstations, so
a stored number must mean what it means to them. See match_enums.

Each Crud/*.cs file is itself generated and regular, so it says exactly which columns a table has, how each is
read, and which may be inserted or updated. Any line this script does not understand stops it: nothing is skipped silently.
"""
import re, sys, pathlib

SRC, OUT = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
# (Rust type, Val variant) by the PIn function that reads the column.
KIND = {'Long': ('i64', 'I64'), 'Int': ('i32', 'I32'), 'Byte': ('u8', 'U8'), 'Bool': ('bool', 'Bool'), 'Double': ('f64', 'F64'),
        'Float': ('f32', 'F32'), 'String': ('String', 'Str'), 'DateT': ('NaiveDateTime', 'DateTime'), 'Date': ('NaiveDate', 'Date'),
        'Time': ('TimeDelta', 'Time'), 'TSpan': ('TimeDelta', 'Time')}
MATCH = next((pathlib.Path(x[len('--match='):]) for x in sys.argv[3:] if x.startswith('--match=')), None)
# Words to replace inside enum names. Only names change: the database stores the numbers.
RENAMES = [x.split('=') for x in sys.argv[3:] if not x.startswith('--match=')]
def neutral(name):
    for old, new in RENAMES:
        name = name.replace(old, new)
    return name

RUST_WORDS = set('as break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return '
                 'self static struct super trait true type unsafe use where while async await box final macro override priv try typeof virtual yield abstract become do unsized gen'.split())

def snake(name):
    s = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', name)
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', s).lower().strip('_')
    s = re.sub(r'_+', '_', s)
    return s + '_' if s in RUST_WORDS else s

def read(path, errors='strict'):
    return path.read_text(encoding='utf-8-sig', errors=errors).replace('\r\n', '\n')

def strip_code(text):
    """Removes comments, attributes and string contents, so that braces and commas mean what they say."""
    text = re.sub(r'"(?:\\.|[^"\\\n])*"', '""', text)
    text = re.sub(r'/\*.*?\*/', '', text, flags=re.S)
    text = re.sub(r'//[^\n]*', '', text)
    return re.sub(r'^\s*\[[^\n]*\]\s*$', '', text, flags=re.M)

def parse_enums(src=None):
    enums = {}
    for path in sorted((src or SRC).rglob('*.cs')):
        # 24.3's source has a few files that aren't UTF-8 (in comments); only its enums are read from it.
        for m in re.finditer(r'\benum\s+(\w+)\s*(?::\s*\w+\s*)?\{([^{}]*)\}', strip_code(read(path, 'replace' if src else 'strict'))):
            values, nxt, names = [], 0, {}
            for item in m.group(2).split(','):
                item = re.sub(r'\[[^\]]*\]', '', item).strip()
                if not item or item.startswith('#'):
                    continue
                name, _, expr = (x.strip() for x in item.partition('='))
                if not re.fullmatch(r'@?\w+', name):
                    values = None
                    break
                name = name.lstrip('@')
                if expr:
                    try:
                        nxt = int(eval(re.sub(r'\(\s*(int|long|byte)\s*\)', '', expr), {'__builtins__': {}}, dict(names)))
                    except Exception:
                        values = None
                        break
                names[name] = nxt
                values.append((neutral(name), nxt))
                nxt += 1
            if values is not None:
                enums.setdefault(m.group(1), values)
    return enums

READ = re.compile(r'^\s*\w+\.(\w+)\s*=\s*(.*);\s*$')
def match_enums(enums, older):
    """24.3's numbering wins for every enum both have: each number 24.3 defines gets 24.3's name (members the newer
    layout renamed or removed come back), and the newer layout's own members are kept only at numbers 24.3 leaves free
    and under names 24.3 doesn't use for another number (GuardianRelationship: the fork added None at 0 and moved
    Father to 6 and Sitter to 23; 24.3 has Father 0 and Sitter 6)."""
    changed = []
    for name, values in enums.items():
        if name not in older:
            continue
        old = older[name]
        by_num, old_names = {}, {v for v, _ in old}
        for v, n in old:
            by_num.setdefault(n, v)
        merged, done = [], set()
        for v, n in values:
            if n in by_num:
                if n not in done:
                    merged.append((by_num[n], n))
                    done.add(n)
            elif v not in old_names:
                merged.append((v, n))
        merged += [(v, n) for n, v in by_num.items() if n not in done]
        if merged != values:
            changed.append(name)
            enums[name] = merged
    return changed

def parse_crud(path):
    text = read(path)
    cls = re.search(r'public class (\w+)Crud', text).group(1)
    table = re.search(r'SELECT \* FROM (\w+)', text).group(1)
    pk = re.search(r'"WHERE (\w+) = "', text).group(1)
    body = re.search(r'public static List<\w+> TableToList\(DataTable table\) \{(.*?)\n\t\t\}', text, re.S).group(1)
    cols, lines = [], body.split('\n')
    i = 0
    while i < len(lines):
        line = lines[i]
        i += 1
        if 'row["' not in line:
            continue
        col = re.search(r'row\["(\w+)"\]', line).group(1)
        if re.match(r'\s*string \w+\s*=\s*row\[', line):       # enum stored as its name
            cols.append((col, 'String', None))
            continue
        m = READ.match(line)
        if not m or m.group(1) != col:
            sys.exit(f'{path.name}: not understood: {line.strip()}')
        rhs = m.group(2)
        pin = re.search(r'PIn\.(\w+)\s*\(', rhs)
        if not pin or pin.group(1) not in KIND:
            sys.exit(f'{path.name}: not understood: {line.strip()}')
        enum = re.match(r'\(([\w.]+)\)\s*PIn\.', rhs)
        cols.append((col, pin.group(1), enum.group(1).split('.')[-1] if enum else None))
    # The first Insert with a column list tells what may be inserted and what is set to NOW().
    ins = re.search(r'command\+="((?:\w+,)*\w+)\) VALUES\("', text)
    inserted = set(ins.group(1).split(',')) if ins else set()
    now = set()
    if ins:
        after = text[ins.end():]
        after = after[:after.index(';\n', after.index('command+=\n') if 'command+=\n' in after else 0)]
        exprs = [x for x in after.split('\n') if re.match(r'\s*\+?\s*(POut\.|DbHelper\.|"\'"|\(|")', x) and 'command' not in x]
        names = ins.group(1).split(',')
        if len(exprs) == len(names):
            now = {n for n, x in zip(names, exprs) if 'DbHelper.Now()' in x}
        elif 'DbHelper.Now()' in after:
            sys.exit(f'{path.name}: {len(names)} inserted columns but {len(exprs)} values')
    comments = re.findall(r'//(\w+) (not allowed to change|can only be set by MySQL|excluded from update)', text)
    no_update = {c for c, _ in comments}
    notes = {c for c in re.findall(r'"param(\w+)",OdDbType\.Text,POut\.StringNote', text)}
    return dict(cls=cls, table=table, pk=pk, cols=cols, inserted=inserted, now=now, no_update=no_update, notes=notes, has_insert=bool(ins))

def main():
    enums = parse_enums()
    if MATCH:
        print('enums given 24.3 numbering:', match_enums(enums, parse_enums(MATCH)))
    crud = [parse_crud(p) for p in sorted((SRC / 'Crud').glob('*Crud.cs'))]
    seen = {}
    for t in crud:
        if t['table'] in seen:
            sys.exit(f"table {t['table']} twice: {seen[t['table']]} and {t['cls']}")
        seen[t['table']] = t['cls']
    OUT.mkdir(parents=True, exist_ok=True)
    head = '// Generated by tools/gen_model.py. Do not edit: run the script again.\n'
    out = [head, '#![allow(non_camel_case_types)]\nuse crate::table::{Col, OnInsert, Table, Val};\nuse chrono::{NaiveDate, NaiveDateTime, TimeDelta};\nuse super::enums::*;\n']
    used, plain = set(), set()
    for t in crud:
        fields, names = [], set()
        for col, pin, enum in t['cols']:
            f = snake(col)
            if f in names:
                sys.exit(f"{t['cls']}.{f} twice")
            names.add(f)
            if enum and enum not in enums:
                plain.add(enum)
                enum = None
            if enum:
                used.add(enum)
            fields.append((col, f, pin, enum))
        out.append(f"\n/// Table `{t['table']}`.\n#[derive(Clone, Debug, PartialEq)]\npub struct {t['cls']} {{\n"
                   + ''.join(f"    pub {f}: {enum or KIND[pin][0]},\n" for _, f, pin, enum in fields) + '}\n')
        cols = []
        for col, f, pin, enum in fields:
            on = 'Now' if col in t['now'] else 'Value' if col in t['inserted'] or col == t['pk'] else 'Skip'
            upd = col != t['pk'] and col not in t['no_update']
            cols.append(f'        Col {{ name: "{col}", on_insert: OnInsert::{on}, update: {str(upd).lower()}, note: {str(col in t["notes"]).lower()} }},\n')
        def get(f, pin, enum):
            v = KIND[pin][1]
            return f'Val::{v}(self.{f}.0 as {KIND[pin][0]})' if enum else f'Val::Str(self.{f}.clone())' if v == 'Str' else f'Val::{v}(self.{f})'
        def put(f, pin, enum):
            m = 'as_' + snake(KIND[pin][1])
            return f'self.{f} = {enum}(v.{m}() as i64)' if enum else f'self.{f} = v.{m}()'
        def dflt(f, pin, enum):
            if enum: return f'{enum}(0)'
            v = KIND[pin][1]
            return {'DateTime': 'crate::table::MIN_DATETIME', 'Date': 'crate::table::MIN_DATE', 'Time': 'TimeDelta::zero()'}.get(v, 'Default::default()')
        out.append(f"impl Default for {t['cls']} {{\n    fn default() -> Self {{\n        Self {{\n" + ''.join(f"            {f}: {dflt(f, p, e)},\n" for _, f, p, e in fields) + '        }\n    }\n}\n')
        pk_i = [c for c, *_ in fields].index(t['pk'])
        out.append(f"impl Table for {t['cls']} {{\n    const NAME: &'static str = \"{t['table']}\";\n    const PK: usize = {pk_i};\n"
                   f"    const COLS: &'static [Col] = &[\n" + ''.join(cols) + '    ];\n    fn get(&self, i: usize) -> Val {\n        match i {\n'
                   + ''.join(f'            {i} => {get(f, p, e)},\n' for i, (_, f, p, e) in enumerate(fields)) + '            _ => unreachable!(),\n        }\n    }\n    fn set(&mut self, i: usize, v: &Val) {\n        match i {\n'
                   + ''.join(f'            {i} => {put(f, p, e)},\n' for i, (_, f, p, e) in enumerate(fields)) + '            _ => unreachable!(),\n        }\n    }\n}\n')
    out.append('\n/// Calls the macro with every table type.\n#[macro_export]\nmacro_rules! for_each_table {\n    ($m:ident) => { $m! { ' + ', '.join(t['cls'] for t in crud) + ' } };\n}\n')
    (OUT / 'tables.rs').write_bytes(''.join(out).encode())
    eo = [head, '#![allow(non_upper_case_globals, non_camel_case_types, non_snake_case)]\n//! Numbers with names, not Rust enums: a newer version may store a value this version does not know, and it must survive.\n']
    for name in sorted(used):
        eo.append(f'\n#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]\npub struct {name}(pub i64);\nimpl {name} {{\n')
        eo += [f"    pub const {v + '_' if v in RUST_WORDS or v == 'Self' or v == 'name' else v}: Self = Self({n});\n" for v, n in enums[name]]
        first = {}
        for v, n in enums[name]:
            first.setdefault(n, v)
        eo.append("    pub fn name(self) -> &'static str {\n        match self.0 {\n" + ''.join(f'            {n} => "{v}",\n' for n, v in first.items()) + '            _ => "",\n        }\n    }\n}\n')
    (OUT / 'enums.rs').write_bytes(''.join(eo).encode())
    print(len(crud), 'tables,', sum(len(t['cols']) for t in crud), 'columns,', len(used), 'enums; kept as numbers:', sorted(plain) or 'none')
    print('tables without an insert:', [t['table'] for t in crud if not t['has_insert']] or 'none')
main()
