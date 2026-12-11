use super::*;

/// The sample of 0.2.0, frozen: what its code writes from a full state, every kind of
/// line (a headset with a name of its own, with the name a nameless pairing gets and
/// with none, the rights of each kind and none, seen with and without an app, a
/// find secret owed and not).
pub(in crate::store) const HEADSETS_0_2_0: &str =
    include_str!("../../../tests/samples/0.2.0/headsets.txt");

fn hex(byte: &str) -> String {
    byte.repeat(32)
}

fn line(text: &str) -> String {
    ["0a", "5c", "f1", "7e", "ab", "99"]
        .iter()
        .fold(text.to_owned(), |t, b| {
            t.replace(&format!("{{{b}}}"), &hex(b))
        })
}

/// The headsets `headsets.txt` of 0.2.0 was written from.
pub(in crate::store) fn full_peers() -> Peers {
    let seen = |at, app: &str| {
        Some(Seen {
            at,
            app: app.into(),
        })
    };
    let peer = |key: u8, name: &str| Peer {
        key: [key; 32],
        name: name.into(),
        access: None,
        mistyped: Vec::new(),
        seen: None,
        owed: None,
        newer: Vec::new(),
    };
    Peers {
        list: vec![
            Peer {
                access: Some(Access {
                    role: role::MAIN,
                    perms: perms::INPUT
                        | perms::MIC
                        | perms::CLIPBOARD
                        | perms::CHANGES
                        | perms::PRIVATE,
                }),
                seen: seen(1_795_000_000, "0.2.0"),
                ..peer(0x0a, "Шолом Олени")
            },
            Peer {
                access: Some(Access {
                    role: role::GUEST,
                    perms: perms::MIC,
                }),
                seen: seen(1_794_000_000, ""),
                owed: Some(([0x1d; 32], 3)),
                ..peer(0x5c, "guest headset")
            },
            Peer {
                access: Some(Access {
                    role: role::MAIN,
                    perms: perms::INPUT | perms::CLIPBOARD,
                }),
                owed: Some(([0x2e; 32], 2)),
                ..peer(0xf1, "")
            },
            peer(0x7e, "headset"),
        ],
        kept: Kept {
            version: 4,
            ..Kept::default()
        },
    }
}

/// The sample is read whole, into the headsets written here, and written again byte
/// for byte. Whatever this format grows to, the first half holds; the second while
/// the version is 4.
#[test]
fn the_sample_of_0_2_0_is_read_whole_and_written_again() {
    let peers = Peers::parse(HEADSETS_0_2_0);
    assert_eq!(peers, full_peers());
    if super::super::VERSION == 4 {
        assert_eq!(full_peers().text(), HEADSETS_0_2_0);
    }
    assert_eq!(peers.access_of(&[0x7e; 32]), UNLISTED);
    assert_eq!(peers.name(&[0xf1; 32]), Some(""));
}

/// Each headset's rights: a line for a headset with other rights than those of one
/// without a line, which is the main one with every right but input and the
/// clipboard.
#[test]
fn rights_are_kept_by_headset() {
    let key = [0xab; 32];
    let text = line("paired {ab}\n")
        .to_uppercase()
        .replace("PAIRED", "paired");
    let guest = format!("{text}access {} guest input mic\n", "AB".repeat(32));
    let peers = Peers::parse(&guest);
    assert!(peers.kept.unknown.is_empty());
    let a = peers.access_of(&key);
    assert!(!a.is_main() && a.may(perms::INPUT | perms::MIC) && !a.may(perms::CHANGES));
    assert!(
        peers
            .text()
            .contains(&line("access {ab} guest input mic\n"))
    );
    let unlisted = Peers::parse(&text).access_of(&key);
    assert_eq!(unlisted, UNLISTED);
    assert!(unlisted.is_main());
    assert!(unlisted.may(perms::MIC | perms::CHANGES | perms::PRIVATE));
    assert!(!unlisted.may(perms::INPUT) && !unlisted.may(perms::CLIPBOARD));
    // Every right is decided for a headset without a line: one added to `perms::ALL`
    // is not among its rights by itself.
    assert_eq!(
        UNLISTED.perms | NOT_UNLISTED,
        perms::ALL,
        "decide whether a headset without a line has the new right"
    );
    assert_eq!(UNLISTED.perms & NOT_UNLISTED, 0);
    // A line written before (every right named, the camera's too) is read: the camera
    // gives nothing, and is not written again.
    let all = line("paired {ab}\naccess {ab} main input mic camera clipboard changes private\n");
    let old = Peers::parse(&all);
    assert_eq!(old.access_of(&key), Access::MAIN);
    let text = old.text();
    assert!(
        text.contains("main input mic clipboard changes private\n") && !text.contains("camera"),
        "{text}"
    );
    // A key that is not one: kept as it was, and nothing more.
    let odd = Peers::parse("access 12 main\n");
    assert!(odd.is_empty() && odd.kept.unknown == ["access 12 main"]);
    // A role or right mistyped: that headset gets no rights at all (not every
    // right, as without a line), and the line stays as it was to put right.
    for bad in [
        "access {ab} boss",
        "access {ab} main fly",
        "access {ab} guest input mike",
        "access {ab}",
    ] {
        let bad = line(bad);
        let peers = Peers::parse(&format!("{}{bad}\n", line("paired {ab}\n")));
        let a = peers.access_of(&key);
        assert!(!a.is_main() && a.perms == 0, "{bad}: {a:?}");
        let text = peers.text();
        assert!(text.contains(&format!("{bad}\n")), "{text}");
        assert_eq!(text.matches("access ").count(), 1, "{text}");
        assert_eq!(Peers::parse(&text).access_of(&key), a, "the same again");
    }
    // A mistyped line beside a good one for the same headset, in either order:
    // no rights while the mistyped one is there, and both lines kept as they were.
    let good = line("access {ab} guest input");
    let typo = line("access {ab} guest inptu");
    let paired = line("paired {ab}\n");
    for text in [
        format!("{paired}{good}\n{typo}\n"),
        format!("{typo}\n{paired}{good}\n"),
    ] {
        let peers = Peers::parse(&text);
        assert_eq!(peers.access_of(&key).perms, 0, "{text}");
        let saved = peers.text();
        assert!(saved.contains(&format!("{good}\n")), "{saved}");
        assert!(saved.contains(&format!("{typo}\n")), "{saved}");
        let again = Peers::parse(&saved);
        assert_eq!(again.access_of(&key).perms, 0);
        assert_eq!(again.text(), saved, "stable");
    }
}

/// The input right as the person at the PC gives it: a headset without a line gets
/// one with its other rights as they were, and taking the right back keeps the line;
/// asking for what it has already changes nothing. A headset not paired, or whose
/// line is mistyped, gets nothing.
#[test]
fn the_input_right_goes_into_the_headsets_line() {
    let key = [0xab; 32];
    let mut peers = Peers::parse(&line("paired {ab}\n"));
    assert_eq!(peers.set_input(&key, false), Some(false), "off already");
    assert!(!peers.text().contains("access"), "nothing written");
    assert_eq!(peers.set_input(&key, true), Some(true));
    assert_eq!(peers.set_input(&key, true), Some(false));
    let text = peers.text();
    assert!(
        text.contains(&line("access {ab} main input mic changes private\n")),
        "{text}"
    );
    let again = Peers::parse(&text);
    assert!(again.access_of(&key).may(perms::INPUT) && again.access_of(&key).is_main());
    assert!(!again.access_of(&key).may(perms::CLIPBOARD));
    assert_eq!(peers.set_input(&key, false), Some(true));
    assert_eq!(peers.access_of(&key), UNLISTED);
    // A guest keeps its role and its other rights.
    let mut guest = Peers::parse(&line("paired {ab}\naccess {ab} guest mic\n"));
    assert_eq!(guest.set_input(&key, true), Some(true));
    let a = guest.access_of(&key);
    assert!(!a.is_main() && a.perms == perms::INPUT | perms::MIC);
    // Not paired, or mistyped: no.
    assert_eq!(guest.set_input(&[0x99; 32], true), None);
    assert!(!guest.contains(&[0x99; 32]));
    let mut typo = Peers::parse(&line("paired {ab}\naccess {ab} main inptu\n"));
    assert_eq!(typo.set_input(&key, true), None);
    assert_eq!(typo.access_of(&key).perms, 0);
}

/// What the file says of a headset it does not trust is left out; lines of a newer
/// version are kept, with their headset (and gone with it) or at the top; a newer
/// version's number stays.
#[test]
fn lines_go_with_their_headset() {
    let text = line(
        "version 7\nlens 2\nseen {99} 5\naccess {99} main input\nowed {99} {ab} 1\n\
         paired {0a} one\nbend {0a} 3\nwhatever\nbend {99} 4\npaired {5c} two words  \n",
    );
    let mut peers = Peers::parse(&text);
    assert!(!peers.contains(&[0x99; 32]), "not paired");
    assert_eq!(peers.name(&[0x5c; 32]), Some("two words"));
    let written = peers.text();
    assert_eq!(
        written,
        line("version 7\nlens 2\nwhatever\npaired {0a} one\nbend {0a} 3\npaired {5c} two words\n")
    );
    assert_eq!(Peers::parse(&written), peers, "the same again");
    assert!(peers.forget(&[0x0a; 32]));
    assert!(!peers.forget(&[0x0a; 32]), "once");
    assert_eq!(
        peers.text(),
        line("version 7\nlens 2\nwhatever\npaired {5c} two words\n")
    );
    // A line that does not read is left out; a later `paired` renames.
    let odd = Peers::parse(&line(
        "paired {0a} a\nseen {0a} soon\nowed {0a} nothex 1\npaired {0a} b\n",
    ));
    assert_eq!(odd.text(), line("version 4\npaired {0a} b\n"));
    // A name of two lines is one line.
    let mut named = Peers::default();
    named.pair([0x0a; 32], " a\nb ");
    assert_eq!(named.name(&[0x0a; 32]), Some("a b"));
}

/// Pairing again keeps the record under the new name; forgetting takes everything of
/// it; seen goes only to a paired headset, with its app kept when none is said.
#[test]
fn a_record_from_pairing_to_forgetting() {
    let (a, b) = ([0x0a; 32], [0x5c; 32]);
    let mut peers = Peers::default();
    assert!(peers.pair(a, "first"));
    assert!(!peers.pair(a, "first"), "nothing new");
    assert!(peers.pair(b, "second"));
    assert_eq!(peers.set_input(&a, true), Some(true));
    assert!(peers.seen(&a, 100, Some("0.2.0-dev+p6")));
    assert!(peers.seen(&a, 300, None));
    assert!(!peers.seen(&[0x99; 32], 1, None), "not paired");
    assert_eq!(
        peers.last_seen(&a),
        Some(&Seen {
            at: 300,
            app: "0.2.0-dev+p6".into()
        })
    );
    assert!(peers.pair(a, "renamed"));
    assert!(peers.access_of(&a).may(perms::INPUT), "kept");
    assert_eq!(
        peers.iter().map(|p| p.key).collect::<Vec<_>>(),
        [a, b],
        "in the order they paired"
    );
    assert!(peers.forget(&a));
    assert_eq!(peers.last_seen(&a), None);
    assert_eq!(peers.access_of(&a), UNLISTED);
    assert!(peers.pair(a, "again"));
    assert!(!peers.access_of(&a).may(perms::INPUT), "nothing of before");
    peers.forget_all();
    assert!(peers.is_empty());
}

/// A headset key of low order is never trusted: not paired, and a `paired` line with
/// one in the file is about no headset.
#[test]
fn a_key_of_low_order_is_never_paired() {
    // A point of order 8, and 0 with the top bit set.
    let low = [
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
        "0000000000000000000000000000000000000000000000000000000000000080",
    ];
    let mut peers = Peers::default();
    for key in low {
        assert!(!peers.pair(from_hex(key).unwrap(), "low"), "{key}");
    }
    assert!(peers.is_empty());
    let text = format!(
        "version 4\npaired {} low\npaired {} kept\n",
        low[0],
        hex("0a")
    );
    let read = Peers::parse(&text);
    assert_eq!(
        read.iter().map(|p| p.key).collect::<Vec<_>>(),
        [[0x0a; 32]],
        "only the honest key"
    );
}

/// A new find secret: the old one stays valid for each paired headset that was off,
/// until it gets the new one or is forgotten; should more be owed than are kept, the
/// newest are.
#[test]
fn old_find_secrets_stay_valid_for_headsets_that_were_off() {
    let (on, off, other_off) = ([1; 32], [2; 32], [3; 32]);
    let mut peers = Peers::default();
    for key in [on, off, other_off] {
        peers.pair(key, "h");
    }
    let first = [0x10; 32];
    peers.renew(first, |k| *k != on);
    let second = [0x20; 32];
    let valid = peers.secrets(second);
    assert_eq!(valid.current, second);
    assert_eq!(
        valid.stale(),
        [first],
        "still valid for those that were off"
    );
    // Another new one while `off` is still away: `off` keeps the first, and forgetting
    // `other_off` takes the one it had.
    peers.renew(second, |k| *k != on);
    assert!(peers.forget(&other_off));
    assert_eq!(peers.secrets([0x30; 32]).stale(), [first]);
    // `off` got the current one: nothing old is valid.
    assert!(peers.gave_find_secret(&off));
    assert!(!peers.gave_find_secret(&off), "once");
    assert!(peers.secrets([0x30; 32]).stale().is_empty());
    // The newest four of many.
    let mut many = Peers::default();
    for i in 1..=6u8 {
        many.pair([i; 32], "h");
        many.renew([i; 32], |k| *k == [i; 32]);
    }
    assert_eq!(
        many.secrets([0; 32]).stale(),
        [[6; 32], [5; 32], [4; 32], [3; 32]],
        "the newest four"
    );
}

/// The view a thread holds stays as it was; the next one taken is the new one.
#[test]
fn a_view_is_replaced_whole() {
    let mut peers = Peers::default();
    let trust = Trust::new(TrustView::of(&peers, [1; 32]));
    let before = trust.now();
    assert!(!before.paired());
    peers.pair([0x0a; 32], "h");
    trust.replace(TrustView::of(&peers, [2; 32]));
    assert!(!before.trusts(&[0x0a; 32]) && before.secrets().current == [1; 32]);
    let now = trust.now();
    assert!(now.paired() && now.trusts(&[0x0a; 32]));
    assert_eq!(now.secrets().current, [2; 32]);
}
