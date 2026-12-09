//! Makes a headset and a PC trust each other, as after pairing, by their files: for the
//! headset's selftest against a real PC app (`scripts/selftest-headset.sh --pc`).
//!
//! Usage: prostir-trust HEADSET_DIR PC_DIR
//!
//! `HEADSET_DIR` gets the headset's `identity` and `paired_hosts` (as the headset app
//! keeps them), `PC_DIR` the PC app's `identity` and a `paired` line in its
//! `headsets.txt` (as in its settings directory, `prostir/` under `XDG_CONFIG_HOME`). Keys there are kept; missing
//! ones are made. Prints both fingerprints. The PC app's own settings of this user are
//! refused: a test's headset is never made trusted there.

// No `unwrap` or `expect`, and `Arc::clone(&x)` for reference-counted clones, as in the
// library (`clippy.toml` lets tests off).
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use prostir_proto::secure::{self, Identity, TrustStore};

/// This user's own settings directory of the PC app (`prostir/` under
/// `XDG_CONFIG_HOME`, or `~/.config`).
fn own_settings() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("prostir"))
}

fn main() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [headset_dir, pc_dir] = args.as_slice() else {
        bail!("usage: prostir-trust HEADSET_DIR PC_DIR");
    };
    for dir in [headset_dir, pc_dir] {
        std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    }
    if let Some(own) = own_settings()
        && std::fs::canonicalize(pc_dir).ok() == std::fs::canonicalize(&own).ok()
    {
        bail!(
            "{} is this user's own Prostir settings: give a test's directory",
            pc_dir.display()
        );
    }
    let headset =
        Identity::load_or_create(&headset_dir.join("identity")).context("the headset's key")?;
    let pc = Identity::load_or_create(&pc_dir.join("identity")).context("the PC's key")?;
    let mut trusted = TrustStore::load(&headset_dir.join("paired_hosts"));
    if !trusted.contains(&pc.public) {
        trusted.add(pc.public, "Prostir selftest PC")?;
    }
    pc_trusts(&pc_dir.join("headsets.txt"), &headset.public)?;
    println!("headset {}", secure::fingerprint(&headset.public));
    println!("pc {}", secure::fingerprint(&pc.public));
    Ok(())
}

/// Has the PC app's `headsets.txt` at `file` trust the headset with key `key`, as
/// after pairing: a `paired` line, unless there is one.
fn pc_trusts(file: &std::path::Path, key: &[u8; 32]) -> Result<()> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    let key = secure::to_hex(key);
    let paired = text.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("paired") && words.next() == Some(key.as_str())
    });
    if !paired {
        // As the PC app writes it: its format's version first.
        let head = if text.is_empty() { "version 4\n" } else { "" };
        let text = format!("{head}{text}paired {key} Prostir selftest\n");
        secure::write_atomic(file, text.as_bytes())
            .with_context(|| format!("writing {}", file.display()))?;
    }
    Ok(())
}
