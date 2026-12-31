/// What gets signed: every program file with its name and size. Shared with examples/sign.rs.
fn message(l: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut l: Vec<_> = l.iter().collect();
    l.sort();
    let mut m = b"osu-HUD update".to_vec();
    for (n, b) in l {
        m.extend((n.len() as u64).to_le_bytes());
        m.extend(n.as_bytes());
        m.extend((b.len() as u64).to_le_bytes());
        m.extend(b);
    }
    m
}
