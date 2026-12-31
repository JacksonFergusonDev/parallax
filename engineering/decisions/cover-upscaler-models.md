# Cover upscaler models

Decided December 12, 2026. This records which models upscale covers, why, and the measurements behind the choice, so none of it needs benchmarking again.

## Decision

1. **`realesr-general-x4v3` is the default.** It's a small convolutional network (SRVGGNetCompact) from [Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN), BSD-3-Clause, and it runs on the Neural Engine.
2. **`4xBHI_dat2_real` stays as a per-cover retry.** It's the previous and only earlier model, a DAT2 transformer by Philip Hofmann under CC BY 4.0, and it runs on the GPU. "Try detailed model" in the review runs it on the cover on screen.
3. **Both ship inside the app.** Nothing is downloaded after installing.

## Why the model changed

DAT2 ran entirely on the GPU and took 12 to 58 seconds a cover. With the Neural Engine allowed, loading it never finished: we stopped it after 2 minutes and again after 9.5 minutes. Its 288-pixel tile becomes a sequence of 82,944 items, past the Neural Engine's usual limit of 16,384 per dimension, and the graph uses 5-D tensors and about 2,500 reshapes and transposes. Those are the likely causes; we didn't isolate which one stalls the compiler. Smaller tiles or a rewrite of the attention layers might load it, and neither was tried.

Compact convolutional models run every operation on the Neural Engine and are about a hundred times faster.

## Measurements

Apple M3, 16 GB, macOS 27.2.1, Xcode 27.2, Core ML at half precision with 288-pixel tiles. Times cover a whole upscale (tiling, inference, resizing and PNG encoding), without model loading. The covers were six low-resolution ones from a real library.

### Seconds per cover

| Cover | Source size | Tiles | DAT2, GPU | `realesr-general-x4v3` | NomosUni SPAN | Nomos8k SPAN strong | LSDIR Compact C3 |
|---|---|---|---|---|---|---|---|
| A | 350×500 | 4 | 12.36 | 0.17 | 0.10 | 0.10 | 0.12 |
| B | 350×500 | 4 | 12.50 | 0.17 | 0.10 | 0.10 | 0.12 |
| C | 469×751 | 6 | 20.52 | 0.25 | 0.15 | 0.15 | 0.18 |
| D | 516×751 | 9 | 37.04 | 0.35 | 0.20 | 0.20 | 0.24 |
| E | 517×800 | 12 | 57.93 | 0.43 | 0.23 | 0.23 | 0.28 |
| F | 521×850 | 12 | 53.38 | 0.43 | 0.23 | 0.23 | 0.28 |

DAT2 is one run. The compact models are the median of three runs on the Neural Engine. On the GPU, `realesr-general-x4v3` took 0.28 to 0.83 seconds (one run). Another copy of the app was running, so expect some variation.

### Loading, size and colour

| Model | Load, then first tile | Converted size | Largest shift in average colour (of 255) | License | Weights from |
|---|---|---|---|---|---|
| DAT2 | about 4 s, then 11 to 13 s | 118 MB (about 21 MB compressed) | 9.8 | CC BY 4.0 | [Hugging Face](https://huggingface.co/Phips/4xBHI_dat2_real) |
| `realesr-general-x4v3` | about 0.9 s, then under 0.1 s | 2.4 MB | 3.5 | BSD-3-Clause | [GitHub release](https://github.com/xinntao/Real-ESRGAN/releases/tag/v0.2.5.0) |
| NomosUni SPAN multijpg | not recorded | 0.9 MB | 7.5 | CC BY 4.0 | [Hugging Face](https://huggingface.co/Phips/4xNomosUni_span_multijpg) |
| Nomos8k SPAN otf strong | not recorded | 0.9 MB | 9.8 | CC BY 4.0 | [Google Drive](https://openmodeldb.info/models/4x-Nomos8k-span-otf-strong) |
| LSDIR Compact C3 | not recorded | 1.2 MB | 2.1 | CC BY 4.0 | [Hugging Face](https://huggingface.co/Phips/4xLSDIRCompactC3) |

The colour figure compares each output's average red, green and blue with the source's, taking the worst of the six covers. It's a rough check, not a quality score.

## Picture quality

The maintainer compared the outputs by eye, flipping between them at full size.

- `realesr-general-x4v3` looked a little worse than DAT2, by a small margin.
- It and Nomos8k SPAN strong were very close. `realesr-general-x4v3` seemed to clean up heavy compression slightly better, and heavily compressed covers are the ones that most need upscaling.
- NomosUni SPAN and LSDIR Compact C3 didn't make the final two.

No objective quality metric was used, since these covers have no full-resolution originals to compare against.

## Other tradeoffs

**Why not SPAN.** Nomos8k SPAN is faster and smaller, but by at most 0.2 seconds a cover and 1.5 MB, which nobody would notice. Its weights are only on Google Drive, which is a fragile source for a pinned build.

**Why bundle DAT2 instead of downloading it on request.** Version 0.1.3's macOS download was about 44 MB. We estimated about 46 MB with both models and 25 MB with only the compact one. Downloading on request would save about 21 MB per download and update and 118 MB installed, but needs hosting, a checksummed download with progress and cancel, removal, and offline and update handling, each a way for it to fail. Revisit if download size becomes a complaint; the review button wouldn't need to change.

**Why a button, not a setting.** You only know a cover needs the slower model after seeing the fast result, and a setting would slow every cover to fix a few.

**Compute units.** The compact model loads with `MLComputeUnits::All`, which picks the Neural Engine on Apple silicon and lets an Intel Mac use its GPU. DAT2 loads with `CPUAndGPU` because of the hang above. Intel Macs weren't tested.

## Reproducing

Weights, by SHA-256:

| File | SHA-256 |
|---|---|
| `realesr-general-x4v3.pth` | `8dc7edb9ac80ccdc30c3a5dca6616509367f05fbc184ad95b731f05bece96292` |
| `4xBHI_dat2_real.safetensors` | `1f651fe8e2b7ad978eee0db9c8de89b7bbfd9d2d671ffababb9baf6e2d5b38f6` |
| `4xNomosUni_span_multijpg.safetensors` | `3bedff643a1ba51b12e0174ebca62649a930ae3e7b0868be9706d8659d4d32a2` |
| `4xNomos8k_span_otf_strong.pth` | `b63dfd3f18da07b46c978f9fb480e6f43f9ece7550ef462c86d5151b93fa6040` |
| `4xLSDIRCompactC3.safetensors` | `8828f49814650bf2a3fe3f347b126323e9e2f2b35eaff5d9bdb0a3e6f16fbd18` |

To try another model, convert it with the build's converter:

```sh
uv run --project scripts --locked --only-group upscale python scripts/convert_upscale_model.py WEIGHTS out/model.mlpackage out/model.mlmodelc "description"
```

To upscale a library book's cover with either shipped model, without changing the book:

```sh
cargo run -p parallax-cli -- library upscale ID out.png
```

Add `--detailed` for DAT2. To see which processor Core ML picks, load the compiled model with [`MLComputePlan`](https://developer.apple.com/documentation/coreml/mlcomputeplan-1w21n) and count each operation's preferred device. Put a time limit on it: for DAT2 with the Neural Engine allowed, it never returns.

The comparison images aren't in this public repository because they're copyrighted covers. The maintainer keeps them, with a side-by-side viewer, the raw timings and the measurement scripts, in `~/Documents/parallax-upscaler-comparison/`.
