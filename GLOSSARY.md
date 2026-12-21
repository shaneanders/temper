# Temper

A self-hosted web flashcard app for writing, organising and practising Markdown Cards, with import from Anki. One person uses it, from any of their devices, over their own private network. Spaced-repetition Review comes later.

## Language

### Content

**Collection**:
Everything a person keeps in Temper: all their Decks, Cards and Tags. There is one Collection per Data Directory.
_Avoid_: profile, library, database

**Deck**:
A named group of Cards. Every Card belongs to exactly one Deck.
_Avoid_: folder, set

**Card**:
A Front and a Back, both written in Markdown, carrying any number of Tags and belonging to one Deck.
_Avoid_: Note, flashcard, fact

**Front**:
The prompt side of a Card, shown first.
_Avoid_: question, field

**Back**:
The answer side of a Card, revealed after the Front.
_Avoid_: answer, field

**Tag**:
A label attached to Cards, used to organise them and to give their Front context, such as which system a question is about. Tags ignore case, contain no whitespace, and are shared across the whole Collection.
_Avoid_: label, category

### Studying

**Practice**:
An ungraded pass through a set of Cards, showing each Front and then revealing its Back.
_Avoid_: study, browse, flip-through, review

**Review**:
A graded answer to a Card at a point in time. A Card's Reviews make up its review history.
_Avoid_: revlog, rep, practice

### Setup

**Data Directory**:
The folder on disk that holds a Collection.
_Avoid_: profile folder, library path

### Anki

**Anki Package**:
A file exported from Anki (`.apkg` or `.colpkg`) that Temper can import.
_Avoid_: deck file, export

**Anki Profile**:
The Anki desktop app's own local data for one Anki user, such as "User 1".
_Avoid_: Anki collection

**Anki Note**:
Anki's unit of content, from which Anki generates its cards. Temper imports each Anki Note as one Card.
_Avoid_: using "Note" for anything in Temper itself
