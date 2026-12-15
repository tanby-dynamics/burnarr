# Regenerates the probe test fixtures in this folder. Needs ffmpeg (with
# libmp3lame and libvorbis) on PATH. The files are committed, so tests don't
# need ffmpeg; run this only to change them, then update the expected values in
# `crates/burnarr-audio/tests/probe.rs` from `ffprobe`, not from burnarr.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Invoke-Ffmpeg {
    & ffmpeg -hide_banner -loglevel error -y @args
    if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed: $args" }
}

$tone = 'sine=frequency=440:sample_rate={0}:duration={1}'

# WAV, title in a LIST/INFO INAM chunk. 0.5 s at 44.1 kHz stereo: 22,050 frames.
Invoke-Ffmpeg -f lavfi -i ($tone -f 44100, 0.5) -ac 2 '-c:a' pcm_s16le `
    -metadata title='Wav Info Title' wav-info-title.wav

# WAV, title only in an `id3 ` chunk (as Mp3tag and foobar2000 write it).
# ffmpeg can't write one, so append the chunk by hand. 0.25 s: 11,025 frames.
Invoke-Ffmpeg -f lavfi -i ($tone -f 44100, 0.25) -ac 2 '-c:a' pcm_s16le `
    -map_metadata -1 -fflags +bitexact wav-id3-chunk.wav
$text = [Text.Encoding]::ASCII.GetBytes('Wav Id3 Title')
$frameBody = [byte[]](@(0) + $text)                     # encoding ISO-8859-1, then text
$frame = [byte[]]([Text.Encoding]::ASCII.GetBytes('TIT2') + `
    [byte[]](0, 0, 0, $frameBody.Length) + [byte[]](0, 0) + $frameBody)
$tag = [byte[]]([Text.Encoding]::ASCII.GetBytes('ID3') + [byte[]](3, 0, 0, 0, 0, 0, $frame.Length) + $frame)
$chunk = [byte[]]([Text.Encoding]::ASCII.GetBytes('id3 ') + [BitConverter]::GetBytes([uint32]$tag.Length) + $tag)
if ($tag.Length % 2 -eq 1) { $chunk += [byte]0 }        # RIFF chunks are word-aligned
$wav = [IO.File]::ReadAllBytes("$PSScriptRoot\wav-id3-chunk.wav") + $chunk
[BitConverter]::GetBytes([uint32]($wav.Length - 8)).CopyTo($wav, 4)
[IO.File]::WriteAllBytes("$PSScriptRoot\wav-id3-chunk.wav", $wav)

# FLAC, mono 48 kHz, Vorbis comment TITLE. 0.25 s: 12,000 frames.
Invoke-Ffmpeg -f lavfi -i ($tone -f 48000, 0.25) -ac 1 '-c:a' flac `
    -metadata title='Flac Title' flac-vorbis-title.flac

# FLAC, 5.1 surround at 48 kHz, no title. 0.25 s: 12,000 frames, 6 channels.
Invoke-Ffmpeg -f lavfi -i ($tone -f 48000, 0.25) -af 'aformat=channel_layouts=5.1' `
    '-c:a' flac -map_metadata -1 flac-5.1.flac

# Ogg Vorbis, Vorbis comment TITLE. 0.5 s at 44.1 kHz stereo: 22,050 frames.
Invoke-Ffmpeg -f lavfi -i ($tone -f 44100, 0.5) -ac 2 '-c:a' libvorbis '-q:a' 0 `
    -metadata title='Ogg Title' ogg-vorbis-title.ogg

# AIFF, title in an ID3 chunk. 0.5 s at 22.05 kHz stereo: 11,025 frames.
Invoke-Ffmpeg -f lavfi -i ($tone -f 22050, 0.5) -ac 2 '-c:a' pcm_s16be `
    -write_id3v2 1 -metadata title='Aiff Title' aiff-id3-title.aiff

# MP3 with a Xing/Info + LAME header (delay and padding known) and an ID3v2
# title. 1 s at 44.1 kHz stereo: 44,100 frames once delay and padding are cut.
Invoke-Ffmpeg -f lavfi -i ($tone -f 44100, 1) -ac 2 '-c:a' libmp3lame '-b:a' 128k `
    -metadata title='Mp3 Title' mp3-xing-id3-title.mp3

# VBR MP3 with no Xing/Info/VBRI header and no title: Symphonia estimates
# its length from the first frames (Symphonia#638). Quiet tone, then loud noise,
# so the first frames are much smaller than the rest.
Invoke-Ffmpeg -f lavfi -i ($tone -f 44100, 1) -f lavfi `
    -i 'anoisesrc=color=white:sample_rate=44100:duration=2' `
    -filter_complex '[0]volume=0.05[a];[a][1]concat=n=2:v=0:a=1,aformat=channel_layouts=stereo' `
    '-c:a' libmp3lame '-q:a' 2 -write_xing 0 -map_metadata -1 mp3-no-xing-header-vbr.mp3

# Not audio, named like audio.
Set-Content -NoNewline -Path not-audio.wav -Value 'This is a text file, not a WAV.'

& ffprobe -v error -count_packets -show_entries stream=nb_read_packets,sample_rate,channels `
    -of csv=p=0 mp3-no-xing-header-vbr.mp3
