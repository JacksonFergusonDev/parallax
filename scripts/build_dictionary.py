#!/usr/bin/env python3
"""Build the compressed offline English dictionary from Princeton WordNet 3.1.

Downloads the pinned WordNet 3.1 database tarball, verifies its SHA-256
digest, and writes deterministic zstd-compressed data files into
`crates/dictionary/data/`. Every generated file stays well below the
repository's 2000 KB large-file hook limit.

Requires `zstd` on PATH.
"""

from __future__ import annotations

import argparse
import shutil
import struct
import subprocess
import tarfile
from dataclasses import dataclass
from pathlib import Path

from download import download_verified

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT = ROOT / "crates" / "dictionary" / "data"
DEFAULT_CACHE = ROOT / "target" / "dictionary-cache" / "wn3.1.dict.tar.gz"

WORDNET_URL = "https://wordnetcode.princeton.edu/wn3.1.dict.tar.gz"
WORDNET_SHA256 = "3f7d8be8ef6ecc7167d39b10d66954ec734280b5bdcd57f7d9eafe429d11c22a"

FORMAT_MAGIC = b"PDIC"
FORMAT_VERSION = 1
CHUNK_SYNSETS = 4096
# Keep each shard safely below the 2000 KB pre-commit large-file limit.
MAX_SHARD_BYTES = 1_750_000
MAX_FILE_BYTES = 1_950_000
EXPECTED_SHARDS = 2

PARTS_OF_SPEECH: tuple[tuple[str, int], ...] = (
    ("noun", 0),
    ("verb", 1),
    ("adj", 2),
    ("adv", 3),
)
ADJ_MARKERS = ("(ip)", "(p)", "(a)")


@dataclass(frozen=True)
class Synset:
    pos: int
    words: tuple[str, ...]
    gloss: str


@dataclass(frozen=True)
class WordNetData:
    pos_counts: tuple[int, int, int, int]
    synsets: list[Synset]
    lemma_senses: dict[str, list[int]]
    exceptions: list[tuple[str, int, str]]


def clean_word(raw: str) -> str:
    """Convert a WordNet synset word token to display form."""
    word = raw.replace("_", " ")
    for marker in ADJ_MARKERS:
        if word.endswith(marker):
            word = word[: -len(marker)]
            break
    return word


def parse_data_lines(
    lines: list[str], pos: int, start_id: int
) -> tuple[list[Synset], dict[int, int]]:
    """Parse a WordNet `data.<pos>` file into synsets and an offset map."""
    synsets: list[Synset] = []
    offsets: dict[int, int] = {}
    for line in lines:
        if not line or line.startswith("  "):
            continue
        meta, _, gloss = line.partition(" | ")
        if not gloss:
            continue
        parts = meta.split()
        offset = int(parts[0])
        word_count = int(parts[3], 16)
        words = tuple(clean_word(parts[4 + 2 * i]) for i in range(word_count))
        synset_id = start_id + len(synsets)
        offsets[offset] = synset_id
        synsets.append(Synset(pos=pos, words=words, gloss=gloss.strip()))
    return synsets, offsets


def parse_index_lines(
    lines: list[str], offset_to_id: dict[int, int]
) -> list[tuple[str, list[int]]]:
    """Parse a WordNet `index.<pos>` file into `(lemma, synset_ids)` pairs."""
    entries: list[tuple[str, list[int]]] = []
    for line in lines:
        if not line or line.startswith("  "):
            continue
        parts = line.split()
        lemma = parts[0].replace("_", " ")
        synset_count = int(parts[2])
        pointer_count = int(parts[3])
        # Format: lemma pos synset_cnt p_cnt [ptr...] sense_cnt tagsense_cnt [offset...]
        first_offset = 4 + pointer_count + 2
        sids: list[int] = []
        for token in parts[first_offset : first_offset + synset_count]:
            sid = offset_to_id.get(int(token))
            if sid is not None:
                sids.append(sid)
        if sids:
            entries.append((lemma, sids))
    return entries


def parse_exception_lines(lines: list[str], pos: int) -> list[tuple[str, int, str]]:
    """Parse a WordNet `<pos>.exc` file into `(inflected, pos, lemma)` tuples."""
    entries: list[tuple[str, int, str]] = []
    for raw in lines:
        line = raw.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) < 2:
            continue
        inflected = parts[0].replace("_", " ")
        for base in parts[1:]:
            entries.append((inflected, pos, base.replace("_", " ")))
    return entries


def load_wordnet(archive_path: Path) -> WordNetData:
    """Read WordNet 3.1 database files directly from the verified tarball."""
    synsets: list[Synset] = []
    offset_maps: dict[int, dict[int, int]] = {}
    counts: list[int] = []
    lemma_senses: dict[str, list[int]] = {}
    exceptions: list[tuple[str, int, str]] = []

    with tarfile.open(archive_path, "r:gz") as tar:
        members = {m.name: m for m in tar.getmembers() if m.isfile()}

        def read_lines(filename: str) -> list[str]:
            key = f"dict/{filename}"
            member = members.get(key)
            if member is None:
                raise FileNotFoundError(f"missing {key} in {archive_path}")
            extracted = tar.extractfile(member)
            if extracted is None:
                raise FileNotFoundError(f"could not read {key} in {archive_path}")
            return extracted.read().decode("utf-8").splitlines()

        for pos_name, pos_id in PARTS_OF_SPEECH:
            parsed, offsets = parse_data_lines(
                read_lines(f"data.{pos_name}"), pos_id, len(synsets)
            )
            synsets.extend(parsed)
            offset_maps[pos_id] = offsets
            counts.append(len(parsed))

        for pos_name, pos_id in PARTS_OF_SPEECH:
            for lemma, sids in parse_index_lines(
                read_lines(f"index.{pos_name}"), offset_maps[pos_id]
            ):
                lemma_senses.setdefault(lemma, []).extend(sids)

        for pos_name, pos_id in PARTS_OF_SPEECH:
            exceptions.extend(
                parse_exception_lines(read_lines(f"{pos_name}.exc"), pos_id)
            )

    exceptions.sort()
    return WordNetData(
        pos_counts=(counts[0], counts[1], counts[2], counts[3]),
        synsets=synsets,
        lemma_senses=lemma_senses,
        exceptions=exceptions,
    )


def encode_varint(buf: bytearray, value: int) -> None:
    """Append an unsigned LEB128 varint to `buf`."""
    if value < 0:
        raise ValueError("varint value must be non-negative")
    while value >= 0x80:
        buf.append((value & 0x7F) | 0x80)
        value >>= 7
    buf.append(value)


def encode_synset_line(synset: Synset) -> bytes:
    """Encode one synset line as `<words>\\t<gloss>`.

    Omits the words field when the synset has a single lowercase word equal to
    its lookup lemma, saving ~1.5 MB uncompressed without losing information.
    """
    if len(synset.words) == 1 and synset.words[0] == synset.words[0].lower():
        words_field = ""
    else:
        words_field = "|".join(synset.words)
    clean_gloss = synset.gloss.replace("\t", " ").replace("\n", " ")
    return f"{words_field}\t{clean_gloss}".encode()


def compress_zstd(data: bytes, level: int = 19) -> bytes:
    """Compress `data` deterministically with the system `zstd` binary."""
    zstd = shutil.which("zstd")
    if zstd is None:
        raise RuntimeError("zstd is required on PATH to build the dictionary")
    result = subprocess.run(
        [zstd, f"-{level}", "-T1", "-q", "-c"],
        input=data,
        capture_output=True,
        check=True,
    )
    return result.stdout


def build_artifacts(
    data: WordNetData,
    *,
    chunk_synsets: int = CHUNK_SYNSETS,
    max_shard_bytes: int = MAX_SHARD_BYTES,
    compress: bool = True,
) -> tuple[bytes, list[bytes]]:
    """Build the binary index payload and sense shard payloads."""
    compressor = compress_zstd if compress else (lambda b: b)

    compressed_chunks: list[bytes] = []
    for start in range(0, len(data.synsets), chunk_synsets):
        raw_chunk = b"\n".join(
            encode_synset_line(s) for s in data.synsets[start : start + chunk_synsets]
        )
        compressed_chunks.append(compressor(raw_chunk))

    shards: list[bytearray] = [bytearray()]
    chunk_table: list[tuple[int, int, int]] = []
    for chunk in compressed_chunks:
        if shards[-1] and len(shards[-1]) + len(chunk) > max_shard_bytes:
            shards.append(bytearray())
        shard_id = len(shards) - 1
        offset = len(shards[-1])
        shards[-1].extend(chunk)
        chunk_table.append((shard_id, offset, len(chunk)))

    sorted_lemmas = sorted(data.lemma_senses.keys())
    lemmas_blob = "\n".join(sorted_lemmas).encode("utf-8")

    senses_blob = bytearray()
    for lemma in sorted_lemmas:
        sids = data.lemma_senses[lemma]
        encode_varint(senses_blob, len(sids))
        for sid in sids:
            encode_varint(senses_blob, sid)

    exc_blob = "\n".join(
        f"{inflected}\t{pos}\t{base}" for inflected, pos, base in data.exceptions
    ).encode("utf-8")

    header = bytearray()
    header.extend(FORMAT_MAGIC)
    header.extend(
        struct.pack(
            "<BHBIIIIH",
            FORMAT_VERSION,
            chunk_synsets,
            len(shards),
            data.pos_counts[0],
            data.pos_counts[1],
            data.pos_counts[2],
            data.pos_counts[3],
            len(chunk_table),
        )
    )
    for shard_id, offset, length in chunk_table:
        header.extend(struct.pack("<BII", shard_id, offset, length))
    header.extend(
        struct.pack("<III", len(lemmas_blob), len(senses_blob), len(exc_blob))
    )
    header.extend(lemmas_blob)
    header.extend(senses_blob)
    header.extend(exc_blob)

    index_bytes = compressor(bytes(header))
    return index_bytes, [bytes(s) for s in shards]


def write_dictionary(archive_path: Path, output_dir: Path) -> None:
    """Build and write `index.zst` and `senses-<n>.zst` into `output_dir`."""
    data = load_wordnet(archive_path)
    index_bytes, shards = build_artifacts(data)

    if len(shards) != EXPECTED_SHARDS:
        raise RuntimeError(
            f"expected {EXPECTED_SHARDS} sense shards, got {len(shards)}; "
            "update crates/dictionary/src/lib.rs if the shard count changed"
        )

    output_dir.mkdir(parents=True, exist_ok=True)
    outputs: list[tuple[str, bytes]] = [("index.zst", index_bytes)]
    for i, shard in enumerate(shards):
        outputs.append((f"senses-{i}.zst", shard))

    for name, payload in outputs:
        if len(payload) > MAX_FILE_BYTES:
            raise RuntimeError(
                f"{name} is {len(payload)} bytes, exceeding limit {MAX_FILE_BYTES}"
            )
        (output_dir / name).write_bytes(payload)

    total = sum(len(payload) for _, payload in outputs)
    print(
        f"Wrote {len(data.lemma_senses)} lemmas, {len(data.synsets)} synsets, "
        f"{len(data.exceptions)} exceptions -> {total / 1024:.1f} KB total:"
    )
    for name, payload in outputs:
        print(f"  {output_dir / name}: {len(payload) / 1024:.1f} KB")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--archive",
        type=Path,
        default=DEFAULT_CACHE,
        help="Path to cache or read wn3.1.dict.tar.gz",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT,
        help="Output directory for compressed dictionary files",
    )
    args = parser.parse_args()

    download_verified(WORDNET_URL, args.archive, WORDNET_SHA256)
    write_dictionary(args.archive, args.output)


if __name__ == "__main__":
    main()
