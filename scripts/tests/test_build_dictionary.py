"""Unit tests for the offline WordNet dictionary builder."""

from __future__ import annotations

import io
import struct
import tarfile
from pathlib import Path

import build_dictionary as bd


def _make_sample_archive(path: Path) -> None:
    files = {
        "dict/data.noun": (
            "  1 License header\n"
            '00001740 03 n 02 book 0 volume 0 000 | a written work or composition; "I am reading a good book"\n'
            "00002000 03 n 01 child 0 000 | a young person of either sex\n"
            "00003000 03 n 01 New_York 0 000 | a city in the United States\n"
        ),
        "dict/data.verb": (
            "  1 License header\n"
            '00004000 38 v 02 run 0 sprint 0 000 | move fast by using feet; "run to the store"\n'
        ),
        "dict/data.adj": (
            "  1 License header\n"
            "00005000 00 a 01 good(p) 0 000 | having desirable or positive qualities\n"
        ),
        "dict/data.adv": (
            "  1 License header\n"
            "00006000 02 r 01 quickly 0 000 | with rapid movements\n"
        ),
        "dict/index.noun": (
            "  1 License header\n"
            "book n 1 0 1 1 00001740\n"
            "child n 1 0 1 1 00002000\n"
            "new_york n 1 0 1 0 00003000\n"
            "volume n 1 0 1 0 00001740\n"
        ),
        "dict/index.verb": (
            "  1 License header\nrun v 1 0 1 1 00004000\nsprint v 1 0 1 0 00004000\n"
        ),
        "dict/index.adj": "  1 License header\ngood a 1 0 1 1 00005000\n",
        "dict/index.adv": "  1 License header\nquickly r 1 0 1 1 00006000\n",
        "dict/noun.exc": "children child\n",
        "dict/verb.exc": "ran run\n",
        "dict/adj.exc": "better good\n",
        "dict/adv.exc": "best well\n",
    }
    with tarfile.open(path, "w:gz") as tar:
        for name, text in files.items():
            raw = text.encode("utf-8")
            info = tarfile.TarInfo(name=name)
            info.size = len(raw)
            tar.addfile(info, io.BytesIO(raw))


def test_clean_word_strips_markers_and_underscores() -> None:
    assert bd.clean_word("physical_entity") == "physical entity"
    assert bd.clean_word("good(p)") == "good"
    assert bd.clean_word("chief(a)") == "chief"
    assert bd.clean_word("alive(ip)") == "alive"


def test_encode_synset_line_omits_redundant_single_lowercase_word() -> None:
    plain = bd.Synset(pos=0, words=("child",), gloss="a young person")
    assert bd.encode_synset_line(plain) == b"\ta young person"

    cased = bd.Synset(pos=0, words=("New York",), gloss="a city")
    assert bd.encode_synset_line(cased) == b"New York\ta city"

    multi = bd.Synset(pos=0, words=("book", "volume"), gloss="a written work")
    assert bd.encode_synset_line(multi) == b"book|volume\ta written work"


def test_load_and_build_artifacts_deterministic(tmp_path: Path) -> None:
    archive = tmp_path / "sample.tar.gz"
    _make_sample_archive(archive)

    data = bd.load_wordnet(archive)
    assert data.pos_counts == (3, 1, 1, 1)
    assert len(data.synsets) == 6
    assert data.lemma_senses["book"] == [0]
    assert data.lemma_senses["new york"] == [2]
    assert data.lemma_senses["good"] == [4]
    assert ("children", 0, "child") in data.exceptions
    assert ("ran", 1, "run") in data.exceptions

    idx_a, shards_a = bd.build_artifacts(
        data, chunk_synsets=4, max_shard_bytes=10_000, compress=False
    )
    idx_b, shards_b = bd.build_artifacts(
        data, chunk_synsets=4, max_shard_bytes=10_000, compress=False
    )
    assert idx_a == idx_b
    assert shards_a == shards_b
    assert idx_a[:4] == bd.FORMAT_MAGIC

    version, chunk_size, shard_count, n, v, a, r, chunks = struct.unpack_from(
        "<BHBIIIIH", idx_a, 4
    )
    assert version == bd.FORMAT_VERSION
    assert chunk_size == 4
    assert shard_count == 1
    assert (n, v, a, r) == (3, 1, 1, 1)
    assert chunks == 2
