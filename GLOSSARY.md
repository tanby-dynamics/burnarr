# Burnarr

Burnarr builds an audio CD from a list of audio files and burns it to a blank disc.

## Language

### Building a project

**Project**:
An ordered list of **Tracks**, a **Gap mode**, an optional **Album title** and an optional **Album artist**, to be burned to one audio CD, saved as a `.burn` file. Its name is the `.burn` file's name.
_Avoid_: Compilation, session, playlist

**Album title**:
The title the user gives a **Project's** audio CD, written to the **Disc** as its CD-Text title. Not the **Project's** name, which is its file's name, though a new **Project** takes its file name from it when first saved.
_Avoid_: CD title, project title, disc label, disc title

**Album artist**:
The artist the user gives a **Project's** audio CD, written to the **Disc** as its CD-Text performer. It is also the **Track artist** of any **Track** that has none of its own.
_Avoid_: Performer, disc artist, project artist

**Gap mode**:
Whether a **Project's** **Tracks** play straight into each other (gapless) or with two seconds of silence between them (2-second gaps).
_Avoid_: Track gaps, pause, pregap (except when talking about the disc format)

**Track**:
One entry in a **Project**: an audio file at a position in the list, which becomes one track on the disc.
_Avoid_: Song, file (except when talking about the audio file itself)

**Track title**:
What a **Track** is called in the **Project** and on the **Disc**: the title the user typed for it, else its audio file's tag title, else the file's name (without its extension on the **Disc**).
_Avoid_: Song title, track name

**Track artist**:
Who a **Track** is by: the artist the user typed for it, else its audio file's tag artist, else the **Album artist**. A **Track** may have none.
_Avoid_: Performer, author

**Error row**:
A **Track** that can't be burned (its file is missing or unreadable, it is under 4 seconds, or it has more than two channels), shown in the list with the reason. It stays in the **Project** until removed or fixed.
_Avoid_: Bad track, invalid track

**Preview**:
To listen to one **Track's** audio file in Burnarr before burning: its file as it is, not as the **Disc** will hold it. Only one **Track** previews at a time; a preview can be paused and resumed, and is never saved in the **Project**.
_Avoid_: Play, listen

**Capacity**:
How much of the disc the **Project** fills: its **Tracks'** total length plus the silence the disc needs (two seconds before the first **Track**, and the gaps when the **Gap mode** has them), measured against an 80-minute CD-R (80:00).
_Avoid_: Metrics, usage, size

### Burning

**Disc**:
The physical optical disc in a **Drive**. Say "CD-R" or "CD-RW" only when naming its type.
_Avoid_: CD, media

**Blank disc**:
A **Disc** with nothing written on it, which a **Project** can be burned to.
_Avoid_: Empty disc, new disc

**Drive**:
An optical drive that can write **Discs**.
_Avoid_: Burner, device, recorder

**Disc status**:
Whether the **Disc** in a **Drive** can be burned to: Ready (a **Blank disc**), No disc, Not blank, Not supported (a **Disc** or **Drive** that can't burn an audio CD), or Busy (the **Drive** is in use by another app, or still finishing an earlier job).
_Avoid_: Media state, drive state

**Burn**:
To write a **Project** to a **Blank disc** in a **Drive**, which turns it into an audio CD.
_Avoid_: Write, record (in UI copy)

**Cache**:
The temporary folder of one **Burn's** converted audio, one file per **Track**, made before the **Disc** is touched and deleted when the Burn dialog closes.
_Avoid_: Temp files, image (the image is what the **Drive** builds from the cache)

### Keeping Burnarr up to date

**Release**:
A published version of Burnarr, with its own version number and installer.
_Avoid_: Build, drop

**Update**:
A **Release** newer than the version of Burnarr that is running. Burnarr tells the user about an Update; the user downloads and installs it themselves.
_Avoid_: Upgrade, patch, new version (in UI copy, say "Burnarr 0.3.0 is available")

**Skipped version**:
An **Update** the user chose not to hear about again. Burnarr doesn't ask about it when it starts, until a newer **Release** comes out. It is still an **Update**: the title bar still says one is available, and checking by hand still reports it.
_Avoid_: Ignored version, dismissed update

**Settings**:
The user's preferences for Burnarr itself, kept apart from any **Project**, such as whether to check for **Updates** when Burnarr starts.
_Avoid_: Options, preferences, config
