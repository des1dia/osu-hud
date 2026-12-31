//! Signs a release: `cargo run --example sign <osu-HUD folder> <sign.key>`.
//! Without the key file it makes a new key and src/sign.pub. Old versions will not accept archives signed with a new key.
//! Never publish sign.key: whoever has it can make updates that the HUD trusts.
use ed25519_compact::{KeyPair, Seed};
use std::{fs, path::Path};
include!("../src/signed.rs");

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [home, key] = &a[..] else { return eprintln!("usage: sign <osu-HUD folder> <sign.key>") };
    if !Path::new(key).exists() {
        let mut s = [0; 32];
        std::io::Read::read_exact(&mut fs::File::open("/dev/urandom").expect("make the key on Linux"), &mut s).unwrap();
        fs::write(key, s).unwrap();
        fs::write("src/sign.pub", *KeyPair::from_seed(Seed::new(s)).pk).unwrap();
        println!("new key: rebuild the program before signing");
        return;
    }
    let k = KeyPair::from_seed(Seed::from_slice(&fs::read(key).unwrap()).unwrap());
    assert_eq!(fs::read("src/sign.pub").unwrap(), *k.pk, "this key does not match src/sign.pub");
    let home = Path::new(home);
    let mut l = vec![];
    for (d, pre) in [(home.to_owned(), ""), (home.join("overlay"), "overlay/")] {
        for f in fs::read_dir(d).unwrap().flatten().filter(|f| f.path().is_file()) {
            let n = format!("{pre}{}", f.file_name().to_string_lossy());
            if n != "signature" {
                l.push((n, fs::read(f.path()).unwrap()));
            }
        }
    }
    fs::write(home.join("signature"), k.sk.sign(message(&l), None).as_ref()).unwrap();
    println!("signed {} files", l.len());
}
