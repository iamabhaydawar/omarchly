"""What the stand-in transcribers hear: each tone is a word."""
import struct

WORDS = "alpha bravo charlie delta echoes foxtrot golf hotel india juliet kilo lima mike november oscar".split()


def word(form):
    """The word for the tone in a posted WAV."""
    at = form.index(b"data", form.index(b"RIFF"))
    size = struct.unpack("<I", form[at + 4 : at + 8])[0]
    s = [x for x in struct.unpack(f"<{size // 2}h", form[at + 8 : at + 8 + size // 2 * 2]) if x]
    pitch = sum((a < 0) != (b < 0) for a, b in zip(s, s[1:])) * 8000 / max(len(s), 1)
    return WORDS[round((pitch - 200) / 30) % len(WORDS)]
