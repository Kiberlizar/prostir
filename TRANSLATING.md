# Translating Prostir

Adding a language takes one file and no code: `lang/<code>.ftl`. The PC app, the settings
window and the headset app all read it, and the language shows up in the language list of
each of them. This page says how to write the file, how to try it, how to check it and how
to send it. You do not need to know Rust.

- [Start a language](#start-a-language)
- [How a message looks](#how-a-message-looks)
- [Placeholders and plurals](#placeholders-and-plurals)
- [Tone](#tone)
- [Glossary](#glossary)
- [Check it: `cargo lang`](#check-it-cargo-lang)
- [Try it without building](#try-it-without-building)
- [Send it](#send-it)
- [Keeping a language up to date](#keeping-a-language-up-to-date)
- [Credit](#credit)
- [What the font can show](#what-the-font-can-show)

## Start a language

1. Pick the code of the language: two or three lowercase letters (`pl`, `es`, `fr`), or
   with a region when it matters (`pt-BR`). Use a hyphen, not an underscore, and the usual
   case (`pt-BR`, not `pt-br`). A name that is no language code (`uk-old.ftl`, a copy kept
   as `pl-2.ftl`) is refused when the project is built, with a message that says so; keep
   such copies outside `lang/`.
2. Copy English and name the copy after the code:

   ```sh
   cp lang/en.ftl lang/pl.ftl
   ```

3. Change the first lines of the copy. Delete the English notes at the top and write, in
   their place, the translators' names (see [Credit](#credit)):

   ```text
   # Translators: Anna Kowalska, Jan Nowak
   ```

   Then change `language-name = English` to what your language calls itself, in itself:
   `language-name = Polski`. The language lists show this name.
4. Translate the text after each `=`. Leave the part before it (the id) as it is.
5. **Delete every message you did not translate.** A message that is not in your file
   is shown in English, so nothing is lost, and the status below can tell what is still to
   do. A message left in English in your file counts as "the same as English".
6. Run the checks (one command, see below) and send the file.

You can send a part of a language. A language is *ready* when it has the menus a person
sees first (pairing, monitors, settings); the rest can follow later. Until then the missing
messages are in English, message by message.

You do not need to touch `lang/dev/`: those are texts of a menu for the people who build the
headset app, and English stands in for them.

## How a message looks

```text
# $count (Number): how many monitors the PC allows at most
headset-monitors-at-most = At most { $count } { $count ->
    [one] monitor
   *[other] monitors
}
```

- `headset-monitors-at-most` is the **id**. Never change it. It starts with the program
  that shows the message: `pc-` (the PC app, its tray, notices and `prostir ctl`),
  `window-` (the settings window), `headset-` (the headset app).
- Everything after `=` is the text. A line that continues the text is indented.
- A line that starts with `#` is a note for you. `## ...` and `### ...` name groups of
  messages ("Pairing", "Monitors"). Notes such as `# $count (Number): ...` say what a
  placeholder stands for. Keep or delete the notes in your copy; they are not shown.
- Each message is a whole sentence or label. Where English joins two messages, the order of
  words in your language may differ: that is why values are placeholders and not pieces
  glued together.
- Do not use an em dash or an en dash (U+2014, U+2013). Use a comma, a colon, a full stop
  or a hyphen. The checks refuse them.
- Quotes and ellipses are fine (“ ” and …) as long as the font has them (it does).

## Placeholders and plurals

**Placeholders** such as `{ $count }`, `{ $name }`, `{ $pc }` are filled in by the program.
Keep every one, spelled as in English, and put it where your language needs it:

```text
# English
headset-pairing-with = Pairing with { $pc }
# Polish
headset-pairing-with = Parowanie z { $pc }
```

Do not translate the name after the `$`. A text that lacks a placeholder of English, or has
one English does not, is refused by the checks, with the message and the placeholder named.

**Plurals.** A message with a number picks the form the language needs. English has two
forms, `one` and `other`; other languages have more, and you write exactly the ones yours
needs. The program asks the language's own rules (CLDR), so you only write the forms:

| Language | Forms for whole numbers |
|---|---|
| English, German, Spanish, Italian | `one`, `other` |
| French | `one`, `other` (0 and 1 are `one`) |
| Polish | `one` (1), `few` (2 to 4, 22 to 24, ...), `many` (0, 5 to 21, 25 to 31, ...) |
| Ukrainian, Russian | `one`, `few`, `many` |
| Japanese, Chinese | `other` only |

Polish, for example:

```text
pc-limit-monitors = Najwyżej { $n } { $n ->
    [one] monitor
    [few] monitory
   *[many] monitorów
}
```

The line that starts with `*` is the **default**: the form used when none of the others
fits. Write it on the form your language uses for most numbers. A plural with a form the
language needs missing is refused, and the message says which form is missing and for
which number: "the plural lacks [few] (as for 2) and [many] (as for 5)". A form the
language does not use is harmless.

A plural of English stays a plural: if English picks the form by a number, so does your
text, with the forms your language needs (a language with one form writes `*[other]` only).
Leaving the choice out, or writing only `*[other]` for a language that has more forms, is
refused, and so is a key that is not a plural form (`[uno]`).

A selector is not always a plural. `{ $answer -> [yes] ... [no] ... *[other] ... }` picks
between words that the program passes in, so its keys are English's: write `[yes]`, not
`[sí]`; the program never passes `sí`, and the default would always show. The checks refuse
a key English's choice does not have. You may leave out a key (its text then comes from the
default), and translate everything after the `]`.

## Tone

- **Neutral and plain.** The text is read by a person using the app, in a headset or in a
  window, not by the people who made it. Write what the button does or what the screen
  says: "Reset", "Default", "Monitors". Do not carry over wording from a conversation
  ("as you asked", "ours", "exactly this").
- **Short.** A label sits on a button in a menu in front of someone's eyes. When two
  wordings mean the same, take the shorter. The headset's menu has tests that check each
  text fits where it is shown (see below); a text that is too long makes the menu draw it
  smaller, and one that still does not fit is refused.
- **One form of address**, the same everywhere. Use the one that is usual in apps in your
  language (formal or informal, as the apps you know do).
- **Whole sentences** for sentences (with a full stop), no full stop for a label or a button.
- Keep names as they are: Prostir, Wi-Fi, USB, H.265, and the names of settings in menus
  that appear in another message.

## Glossary

Use one word in your language for each of these, in every message.

| Term | What it is | Note |
|---|---|---|
| monitor | A virtual screen that Prostir makes on the PC and shows in the headset. | Not the PC's own physical display, which the texts call a *display of the PC* or *PC screen*. |
| headset | The VR headset the person wears. | Use the everyday word for it in your language. |
| PC | The computer Prostir runs on and streams from. | Keep "PC" or use the usual word for the computer. |
| pairing | The one-time introduction of a headset and a PC with a code, after which they trust each other. | "Paired" = introduced; "forget" = remove the trust. |
| profile | A saved arrangement of monitors that can be brought back with one press. | Not a user account. |

## Check it: `cargo lang`

You need Rust (<https://rustup.rs>); the command builds only a small part of the project, not
the whole program.

```sh
cargo lang            # every language: translated, missing, changed in English, ready
cargo lang pl         # one language in full: what is wrong, what is missing
cargo lang my.ftl     # a file that is not in lang/ (yet)
```

A long list shows its first few ids; add `--all` to see every one.

`cargo lang pl` prints, for `lang/pl.ftl`:

- **what is wrong**, each with its line and the message: the file does not parse; there is no
  `language-name`; a message English does not have (a typo in an id); a placeholder, term or
  attribute that differs from English; a plural form the language needs and the message
  lacks; a character the headset's font cannot draw; a long dash; a text that cannot be
  made. These must be fixed.
- **translated**: how many of English's messages the file has, of how many.
- **missing**: what is not translated yet (shown in English). Not an error.
- **the same as English**: messages whose text is English word for word. Either not
  translated yet (delete them) or a word that is the same in your language (keep them).
- **changed in English since translated**: see [below](#keeping-a-language-up-to-date).
- **ready**: yes when the file has every message of the first menus and nothing is wrong.
  The list of those menus (pairing, monitors, the settings pages and the headset's welcome)
  is `READY` in `crates/prostir-lang/src/status.rs`.

The same checks run in `cargo test -p prostir-lang`, which is what the project's tests and
CI run, for every language file, so a broken file fails there with the same messages.
`cargo test` also checks, for every language, that the headset's menu fits (no text runs
out of its place) and that the settings window's and the PC's texts come out whole. A
file with some messages missing passes all of it.

## Try it without building

You do not have to rebuild anything to see your file. Put it where each program looks for
dropped-in languages. A file for a language that is not built in adds the language; one for
a built-in language replaces its messages one by one.

- **PC app and settings window** (they share a folder): `~/.local/share/prostir/lang/settings/pl.ftl`
  (also under each folder of `$XDG_DATA_DIRS`). Choose the language under Look in the
  settings window; the tray and the notices change with it, with no restart. A terminal
  command (`prostir ctl`, `prostir --help`) speaks the language of the terminal
  (`LANGUAGE`, `LC_ALL`, `LANG`).
- **Headset app**: `Android/data/dev.prostir.client/files/lang/pl.ftl` in the headset's
  storage (copy it over USB or with `adb push pl.ftl /sdcard/Android/data/dev.prostir.client/files/lang/`).
  Choose the language in the menu: Settings, Language. The list shows a new file at
  once.

A line the program cannot read is skipped (and logged), and the text falls back to English.
The menu of the headset tells what is wrong with a language file it loaded.

## Send it

Open a pull request against `dev/0.2.0` with the one file `lang/<code>.ftl` (fork the
repository, add the file, push, open the pull request; GitHub's web page can do all of it).
The tests run on it and say what to change. Say in the description who translated it, and,
if you used a translation tool, which, and that you read the result (the rules of
[CONTRIBUTING.md](CONTRIBUTING.md) hold for texts as for code). The file is built into the
programs when it is merged; nothing else in the code changes.

A hosted translation tool may come later, when someone who does not use git asks for it.

## Keeping a language up to date

English changes. A translation made from older English text is *older than its English*, and
`cargo lang pl` lists those messages under "changed in English since translated", so that
the translator knows which to read again.

How it is known, and what the translator does not have to do: for each translated message
the project keeps two short fingerprints, one of the English text and one of the
translation, **as they were when the translation was last recorded**. They are in
`crates/prostir-lang/stamps/<code>.txt`, a file next to the code and not in your language
file, so a translator edits only the `.ftl`. A message is "changed in English" when English
no longer has the recorded fingerprint and the translation still has its own, that is,
nobody has updated the translation since English moved.

When the translation was edited since the recording and English changed too, nothing can
tell whether the edit followed English or mended something else (a typo, say). Such a
message is listed apart, as *edited, and English changed too*, for whoever merges it to read
once and then record. So the sequence for a message is: it is listed as changed in English;
the translator edits it; it is listed as to check until the next recording, which writes it
down and ends the listing.

Recording is done by whoever merges a translation or changes English:

```sh
cargo lang stamp pl          # record new and edited messages; leave the old ones listed
cargo lang stamp pl --all    # English changed only in ways a translation need not follow:
                             # take every message as up to date
```

A language with no stamps yet shows "not known" instead of a number. This needs no git
history, so it works in a shallow clone and after a rename or a reformat.

## Credit

Name the translators in a comment at the top of the file, before the first message:

```text
# Translators: Anna Kowalska, Jan Nowak
```

Names are separated by commas, and a name can be a nickname. The headset app shows them on
its Help page ("Translation: Anna Kowalska, Jan Nowak"), and the settings window shows them
under the language choice in Look, for the language shown. Write the names in letters the
font has (see below). A name with a character that draws nothing (a direction mark, a
zero-width character), a name of more than sixty letters, and names past the twelfth are left
out.

The line is for people's names only, and everyone who uses the language sees it. Anything
else about the translation, for instance that a machine made it and nobody has read it
through yet, goes in a line of its own, which is not shown:

```text
# Translation status: machine translation, not read by a person yet
```

## What the font can show

The headset draws its menu with Noto Sans, one character at a time, without shaping. It has
**Latin, Cyrillic and Greek** letters (with their accents), and the usual punctuation. It
does not have Arabic, Hebrew, Devanagari, Thai, Chinese, Japanese or Korean, and cannot
join or reorder letters as those scripts need, so the menu would show empty boxes or the
wrong order. Until a font and text shaping are added (a separate piece of work, after
0.2.0), a file with such characters is refused by the checks with a message that names the
character, for example:

```text
line 3: language-name: the headset's font has no glyph for 'ا' (U+0627), so the menu would draw empty boxes. ...
```

Right-to-left languages need that same work. If your language is one of them, please open an
issue; it will be added when the font and shaping are.
