//! PDF comics to CBZ. Most comic PDFs are scans with one JPEG per page,
//! which are copied out unchanged. Other pages (vector art, text, several
//! images, masks or unusual colour) are drawn with hayro, a pure-Rust PDF
//! renderer, and saved as JPEG. Like CBR and CB7, the result is a CBZ, so
//! the reader and device sending work on it as on any other comic.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufWriter, Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::content::TypedIter;
use hayro::hayro_syntax::content::ops::TypedInstruction;
use hayro::hayro_syntax::object::{Array, Dict, Name, ObjRef, Stream};
use hayro::hayro_syntax::page::Page;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use rayon::prelude::*;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::comicinfo::ComicInfo;
use crate::convert::Converted;
use crate::entries::{MAX_ENTRIES, MAX_PAGE_BYTES, SkipReason, Skipped};
use crate::error::{Error, Result, io};
use crate::pdf_child;

/// Longest side of a page drawn from vector content, in pixels: enough for
/// a Kobo Elipsa or Kindle Scribe screen.
const DRAWN_LONG_SIDE: f32 = 2560.0;
/// Pages are never drawn larger than this on either side.
const MAX_SIDE: f32 = 6000.0;
/// JPEG quality for drawn pages.
const JPEG_QUALITY: u8 = 90;
/// Pages drawn at once, bounding memory to a few hundred megabytes.
const BATCH: usize = 16;
/// How far a scan's shape may differ from its page's and still count as
/// the whole page.
const ASPECT_TOLERANCE: f64 = 0.02;

/// Whether a file is a PDF, from its first bytes.
pub fn is_pdf(path: &Path) -> bool {
    let mut head = [0u8; 1024];
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let n = file.read(&mut head).unwrap_or(0);
    // The header may follow a little junk, which readers tolerate.
    head[..n].windows(5).any(|w| w == b"%PDF-")
}

/// One page of the output: its bytes and file extension.
struct Out {
    data: Vec<u8>,
    ext: &'static str,
}

/// Writes every page of the PDF at `src` into a new CBZ at `dest`, with a
/// ComicInfo.xml holding the PDF's title and author when it has them.
/// `dest` appears only once it is complete. The app and the CLI do this in a
/// child process (see [`crate::run_child_if_asked`]).
pub fn pdf_to_cbz(src: &Path, dest: &Path) -> Result<Converted> {
    match pdf_child::host() {
        Some(child) => child.convert(src, dest),
        None => convert_here(src, dest, &|| {}),
    }
}

/// [`pdf_to_cbz`] in this process, calling `batch_done` as pages are read.
pub(crate) fn convert_here(src: &Path, dest: &Path, batch_done: &dyn Fn()) -> Result<Converted> {
    let data: Arc<Vec<u8>> = Arc::new(fs::read(src).map_err(io(src))?);
    let pdf = open(src, &data)?;
    let count = pdf.pages().len();
    if count == 0 {
        return Err(Error::NoPages(src.to_path_buf()));
    }
    if count > MAX_ENTRIES {
        return Err(Error::TooManyEntries {
            path: src.to_path_buf(),
            limit: MAX_ENTRIES,
        });
    }
    let info = comic_info(&pdf);

    let dir = dest.parent().unwrap_or(Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir).map_err(io(dir))?;
    let mut zip = ZipWriter::new(BufWriter::new(tmp.as_file()));
    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(false);
    let zip_err = |e: zip::result::ZipError| Error::Damaged {
        path: dest.to_path_buf(),
        message: e.to_string(),
    };
    let mut result = Converted {
        pages: 0,
        comic_info: info.is_some(),
        skipped: Vec::new(),
    };
    let width = count.to_string().len().max(3);
    let indices: Vec<usize> = (0..count).collect();
    for batch in indices.chunks(BATCH) {
        // Each thread parses its own copy of the document: hayro's pages
        // borrow from the document and can't be shared between threads.
        let pages: Vec<(usize, Option<Out>)> = batch
            .par_iter()
            .map_init(
                || Pdf::new(Arc::clone(&data)).ok(),
                |pdf, &index| {
                    let out = pdf.as_ref().and_then(|pdf| {
                        let page = pdf.pages().get(index)?;
                        page_image(page)
                    });
                    (index, out)
                },
            )
            .collect();
        batch_done();
        for (index, out) in pages {
            let name = format!("{:0width$}", index + 1);
            match out {
                Some(out) if out.data.len() as u64 <= MAX_PAGE_BYTES => {
                    zip.start_file(format!("{name}.{}", out.ext), stored)
                        .map_err(zip_err)?;
                    zip.write_all(&out.data).map_err(io(dest))?;
                    result.pages += 1;
                }
                _ => result.skipped.push(Skipped {
                    name: format!("page {}", index + 1),
                    reason: SkipReason::Unreadable,
                }),
            }
        }
    }
    if result.pages == 0 {
        return Err(Error::NoPages(src.to_path_buf()));
    }
    if let Some(info) = &info {
        zip.start_file("ComicInfo.xml", SimpleFileOptions::default())
            .map_err(zip_err)?;
        zip.write_all(info.to_xml().as_bytes()).map_err(io(dest))?;
    }
    let writer = zip.finish().map_err(zip_err)?;
    drop(writer);
    tmp.persist(dest).map_err(|e| Error::Io {
        path: dest.to_path_buf(),
        source: e.error,
    })?;
    Ok(result)
}

fn open(path: &Path, data: &Arc<Vec<u8>>) -> Result<Pdf> {
    use hayro::hayro_syntax::LoadPdfError;
    Pdf::new(Arc::clone(data)).map_err(|e| match e {
        LoadPdfError::Decryption(_) => Error::Encrypted(path.to_path_buf()),
        LoadPdfError::Invalid => Error::Damaged {
            path: path.to_path_buf(),
            message: "not a readable PDF".into(),
        },
    })
}

/// A page as an image file: the scan itself when the page is one JPEG
/// covering it, otherwise drawn.
fn page_image(page: &Page<'_>) -> Option<Out> {
    if let Some(jpeg) = whole_page_jpeg(page) {
        return Some(Out {
            data: jpeg,
            ext: "jpg",
        });
    }
    // Builds that unwind (debug ones) skip a page that panics. Release builds
    // abort instead, which only ends the child process the PDF is read in.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if too_costly(page) { None } else { draw(page) }
    }))
    .ok()
    .flatten()
    .map(|data| Out { data, ext: "jpg" })
}

/// The JPEG bytes of a page that draws exactly one image and nothing else,
/// when that image is a plain RGB or grey JPEG shaped like the page.
fn whole_page_jpeg(page: &Page<'_>) -> Option<Vec<u8>> {
    let mut image = None;
    let mut ops = page.typed_operations();
    while let Some(op) = ops.next() {
        match op {
            TypedInstruction::SaveState(_)
            | TypedInstruction::RestoreState(_)
            | TypedInstruction::Transform(_)
            | TypedInstruction::BeginMarkedContent(_)
            | TypedInstruction::BeginMarkedContentWithProperties(_)
            | TypedInstruction::EndMarkedContent(_)
            | TypedInstruction::MarkedContentPoint(_)
            | TypedInstruction::MarkedContentPointWithProperties(_)
            | TypedInstruction::RenderingIntent(_)
            | TypedInstruction::FlatnessTolerance(_) => {}
            TypedInstruction::XObject(x) if image.is_none() => {
                image = Some(page.resources().get_x_object(x.0)?);
            }
            _ => return None,
        }
    }
    let stream = image?;
    let dict = stream.dict();
    let name = |key: &[u8]| dict.get::<hayro::hayro_syntax::object::Name<'_>>(key);
    if name(b"Subtype").as_deref() != Some(b"Image".as_slice())
        || dict.contains_key(b"SMask")
        || dict.contains_key(b"Mask")
        || dict.contains_key(b"Decode")
        || dict.contains_key(b"ImageMask")
        // A lone JPEG filter, given as a name (an array is drawn instead).
        || name(b"Filter").as_deref() != Some(b"DCTDecode".as_slice())
    {
        return None;
    }
    let colour = name(b"ColorSpace")?;
    if !matches!(colour.as_ref(), b"DeviceRGB" | b"DeviceGray") {
        return None;
    }
    let (w, h) = (dict.get::<f64>(b"Width")?, dict.get::<f64>(b"Height")?);
    let (pw, ph) = page.render_dimensions();
    let (pw, ph) = (f64::from(pw), f64::from(ph));
    if w <= 0.0 || h <= 0.0 || pw <= 0.0 || ph <= 0.0 {
        return None;
    }
    // A rotated page shows the scan sideways; draw it instead.
    if ((w / h) / (pw / ph) - 1.0).abs() > ASPECT_TOLERANCE {
        return None;
    }
    let data: Cow<'_, [u8]> = stream.raw_data();
    data.starts_with(&[0xFF, 0xD8]).then(|| data.into_owned())
}

/// Draws a page on white at about the resolution of its largest image, or
/// at [`DRAWN_LONG_SIDE`] when it has none, and encodes it as JPEG.
fn draw(page: &Page<'_>) -> Option<Vec<u8>> {
    let (pw, ph) = page.render_dimensions();
    if pw <= 0.0 || ph <= 0.0 {
        return None;
    }
    let long = pw.max(ph);
    // At least the page's own size, unless that is past the largest drawn.
    let scale = (largest_image_side(page).unwrap_or(DRAWN_LONG_SIDE) / long)
        .max(1.0)
        .min(MAX_SIDE / long);
    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    if w == 0 || h == 0 {
        return None;
    }
    // Drawn on opaque white, so premultiplied RGBA is plain RGBA.
    let rgb: Vec<u8> = pixmap
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    let image = image::RgbImage::from_raw(w, h, rgb)?;
    let mut out = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&image)
        .ok()?;
    Some(out.into_inner())
}

/// Most dashes one page may be drawn with. Each takes memory, and a short
/// line can be asked for billions of them.
const MAX_DASHES: f64 = 10_000_000.0;
/// Most entries accepted in a single dash pattern array (`/D` or `d`).
const MAX_DASH_ARRAY_LEN: usize = 64;
/// Most tiling pattern repetitions allowed across one page, even with no
/// dashed strokes inside the pattern.
const MAX_TILES: f64 = 1_000_000.0;
/// Widest or tallest image dimension accepted before drawing. Also bounds
/// fax-encoded images whose decoders allocate by declared width.
const MAX_IMAGE_SIDE: usize = 100_000;
/// Most total pixels accepted for a single embedded image XObject.
const MAX_IMAGE_PIXELS: u64 = 250_000_000;
/// Deepest nesting of Form XObjects, ExtGState soft masks and tiling patterns
/// inspected before rejecting a page.
const MAX_RECURSION_DEPTH: usize = 32;
/// Most unique nested Form XObject, soft-mask or tiling-pattern streams
/// inspected on one page, bounding exponential DAGs and large resource tables.
const MAX_INSPECTED_STREAMS: usize = 256;

/// Whether drawing `page` would take memory or time out of all proportion,
/// inspecting page instructions as well as referenced Form XObjects,
/// `ExtGState` dash patterns / soft masks, Image XObjects / SMasks, and
/// tiling patterns.
fn too_costly(page: &Page<'_>) -> bool {
    let (pw, ph) = page.render_dimensions();
    let mut inspector = CostInspector {
        dashes: 0.0,
        inspected_streams: 0,
        active: HashSet::new(),
        form_cache: HashMap::new(),
        page_dims: (f64::from(pw).abs().max(1.0), f64::from(ph).abs().max(1.0)),
    };
    let resources = page_resources_dict(page);
    inspector.inspect_ops(
        page.typed_operations(),
        resources.as_ref(),
        resources.as_ref(),
        0.0,
        1.0,
        0,
    )
}

struct CostInspector {
    dashes: f64,
    inspected_streams: usize,
    active: HashSet<ObjRef>,
    /// Memoized clean Form XObject dash totals (at `dash_multiplier = 1.0`),
    /// keyed by `(ObjRef, initial_density.to_bits())` so benign repeated icons
    /// do not trip `MAX_INSPECTED_STREAMS`.
    form_cache: HashMap<(ObjRef, u64), f64>,
    page_dims: (f64, f64),
}

impl CostInspector {
    fn inspect_ops(
        &mut self,
        mut ops: TypedIter<'_>,
        own_resources: Option<&Dict<'_>>,
        resources: Option<&Dict<'_>>,
        initial_density: f64,
        dash_multiplier: f64,
        depth: usize,
    ) -> bool {
        if depth > MAX_RECURSION_DEPTH {
            return true;
        }
        // Inspect any tiling patterns defined directly on these resources
        // (not inherited ones, which were already inspected on the parent) so
        // hostile `/PatternType 1` streams are caught regardless of how a
        // colour-space operator activates them.
        if let Some(res) = own_resources
            && self.inspect_resource_patterns(res, dash_multiplier, depth)
        {
            return true;
        }

        let mut path = 0.0;
        let (mut density, mut saved) = (initial_density, Vec::new());
        let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
        let apart = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);

        while let Some(op) = ops.next() {
            match op {
                TypedInstruction::SaveState(_) => saved.push(density),
                TypedInstruction::RestoreState(_) => density = saved.pop().unwrap_or(density),
                TypedInstruction::DashPattern(d) => {
                    let Some(parsed) = dash_density(d.0) else {
                        return true;
                    };
                    density = parsed;
                }
                TypedInstruction::SetGraphicsState(gs) => {
                    if let Some(ext) = resources
                        .and_then(|res| res.get::<Dict<'_>>(b"ExtGState"))
                        .and_then(|states| states.get::<Dict<'_>>(gs.0.as_ref()))
                    {
                        if let Some(d_entry) = ext.get::<Array<'_>>(b"D")
                            && let Some(dash_array) = d_entry.iter::<Array<'_>>().next()
                        {
                            let Some(parsed) = dash_density(&dash_array) else {
                                return true;
                            };
                            density = parsed;
                        }
                        if let Some(smask) = ext.get::<Dict<'_>>(b"SMask") {
                            let group_ref = smask.get_ref(b"G");
                            if group_ref.is_some_and(|r| self.active.contains(&r)) {
                                return true;
                            }
                            if let Some(group) = smask.get::<Stream<'_>>(b"G")
                                && self.inspect_form(
                                    &group,
                                    group_ref,
                                    resources,
                                    density,
                                    dash_multiplier,
                                    depth + 1,
                                )
                            {
                                return true;
                            }
                        }
                    }
                }
                TypedInstruction::MoveTo(m) => {
                    at = (m.0.as_f64(), m.1.as_f64());
                    start = at;
                }
                TypedInstruction::LineTo(l) => {
                    let to = (l.0.as_f64(), l.1.as_f64());
                    path += apart(at, to);
                    at = to;
                }
                // A curve is no longer than the line through its control points.
                TypedInstruction::CubicTo(c) => {
                    let (a, b) = ((c.0.as_f64(), c.1.as_f64()), (c.2.as_f64(), c.3.as_f64()));
                    let to = (c.4.as_f64(), c.5.as_f64());
                    path += apart(at, a) + apart(a, b) + apart(b, to);
                    at = to;
                }
                TypedInstruction::CubicStartTo(c) => {
                    let (a, to) = ((c.0.as_f64(), c.1.as_f64()), (c.2.as_f64(), c.3.as_f64()));
                    path += apart(at, a) + apart(a, to);
                    at = to;
                }
                TypedInstruction::CubicEndTo(c) => {
                    let (a, to) = ((c.0.as_f64(), c.1.as_f64()), (c.2.as_f64(), c.3.as_f64()));
                    path += apart(at, a) + apart(a, to);
                    at = to;
                }
                TypedInstruction::RectPath(r) => {
                    path += 2.0 * (r.2.as_f64().abs() + r.3.as_f64().abs());
                }
                TypedInstruction::ClosePath(_) => {
                    path += apart(at, start);
                    at = start;
                }
                TypedInstruction::StrokePath(_)
                | TypedInstruction::CloseAndStrokePath(_)
                | TypedInstruction::FillAndStrokeEvenOdd(_)
                | TypedInstruction::FillAndStrokeNonZero(_)
                | TypedInstruction::CloseFillAndStrokeEvenOdd(_)
                | TypedInstruction::CloseFillAndStrokeNonZero(_) => {
                    self.dashes += path * density * dash_multiplier;
                    path = 0.0;
                    if !self.dashes.is_finite() || self.dashes > MAX_DASHES {
                        return true;
                    }
                }
                TypedInstruction::FillPathNonZero(_)
                | TypedInstruction::FillPathEvenOdd(_)
                | TypedInstruction::FillPathNonZeroCompatibility(_)
                | TypedInstruction::EndPath(_) => path = 0.0,
                TypedInstruction::XObject(x) => {
                    if let Some(xobjects) =
                        resources.and_then(|res| res.get::<Dict<'_>>(b"XObject"))
                    {
                        let obj_ref = xobjects.get_ref(x.0.as_ref());
                        if obj_ref.is_some_and(|r| self.active.contains(&r)) {
                            return true;
                        }
                        if let Some(stream) = xobjects.get::<Stream<'_>>(x.0.as_ref()) {
                            let subtype = stream.dict().get::<Name<'_>>(b"Subtype");
                            match subtype.as_deref() {
                                Some(b"Form") => {
                                    if self.inspect_form(
                                        &stream,
                                        obj_ref,
                                        resources,
                                        density,
                                        dash_multiplier,
                                        depth + 1,
                                    ) {
                                        return true;
                                    }
                                }
                                _ => {
                                    if self.inspect_image(&stream, obj_ref, depth + 1) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn inspect_image(
        &mut self,
        stream: &Stream<'_>,
        obj_ref: Option<ObjRef>,
        depth: usize,
    ) -> bool {
        if depth > MAX_RECURSION_DEPTH {
            return true;
        }
        let dict = stream.dict();
        if fax_too_wide(dict) || image_too_large(dict) {
            return true;
        }
        let obj_ref = obj_ref.or_else(|| dict.obj_id().map(ObjRef::from));
        if let Some(r) = obj_ref
            && !self.active.insert(r)
        {
            return true;
        }
        let smask_ref = dict.get_ref(b"SMask");
        let costly = if smask_ref.is_some_and(|r| self.active.contains(&r)) {
            true
        } else if let Some(smask) = dict.get::<Stream<'_>>(b"SMask") {
            self.inspect_image(&smask, smask_ref, depth + 1)
        } else {
            false
        };
        if let Some(r) = obj_ref {
            self.active.remove(&r);
        }
        costly
    }

    fn inspect_form(
        &mut self,
        stream: &Stream<'_>,
        obj_ref: Option<ObjRef>,
        parent_resources: Option<&Dict<'_>>,
        density: f64,
        dash_multiplier: f64,
        depth: usize,
    ) -> bool {
        if depth > MAX_RECURSION_DEPTH {
            return true;
        }
        let obj_ref = obj_ref.or_else(|| stream.dict().obj_id().map(ObjRef::from));
        if let Some(r) = obj_ref {
            if self.active.contains(&r) {
                // Self-referential or cyclic Form XObject graph.
                return true;
            }
            if let Some(&unit_dashes) = self.form_cache.get(&(r, density.to_bits())) {
                self.dashes += unit_dashes * dash_multiplier;
                return !self.dashes.is_finite() || self.dashes > MAX_DASHES;
            }
        }
        self.inspected_streams += 1;
        if self.inspected_streams > MAX_INSPECTED_STREAMS {
            return true;
        }
        if let Some(r) = obj_ref {
            self.active.insert(r);
        }
        let child_resources = stream.dict().get::<Dict<'_>>(b"Resources");
        let effective_resources = child_resources.as_ref().or(parent_resources);
        let dashes_before = self.dashes;
        let costly = match stream.decoded() {
            Ok(data) => self.inspect_ops(
                TypedIter::new(&data),
                child_resources.as_ref(),
                effective_resources,
                density,
                dash_multiplier,
                depth,
            ),
            Err(_) => false,
        };
        if let Some(r) = obj_ref {
            self.active.remove(&r);
            if !costly && dash_multiplier > 0.0 && dash_multiplier.is_finite() {
                let unit_dashes = (self.dashes - dashes_before) / dash_multiplier;
                if unit_dashes.is_finite() {
                    self.form_cache.insert((r, density.to_bits()), unit_dashes);
                }
            }
        }
        costly
    }

    fn inspect_resource_patterns(
        &mut self,
        resources: &Dict<'_>,
        dash_multiplier: f64,
        depth: usize,
    ) -> bool {
        let Some(patterns) = resources.get::<Dict<'_>>(b"Pattern") else {
            return false;
        };
        for name in patterns.keys() {
            let obj_ref = patterns.get_ref(name.as_ref());
            if obj_ref.is_some_and(|r| self.active.contains(&r)) {
                return true;
            }
            // Count every pattern dictionary entry against the stream budget so
            // a bomb cannot hide behind dozens of dummy entries.
            self.inspected_streams += 1;
            if self.inspected_streams > MAX_INSPECTED_STREAMS {
                return true;
            }
            let Some(stream) = patterns.get::<Stream<'_>>(name.as_ref()) else {
                continue;
            };
            if stream.dict().get::<i32>(b"PatternType") != Some(1) {
                continue;
            }
            if depth >= MAX_RECURSION_DEPTH {
                return true;
            }
            let tile_factor = tiling_multiplier(stream.dict(), self.page_dims);
            let combined_tiles = dash_multiplier * tile_factor;
            if !tile_factor.is_finite() || !combined_tiles.is_finite() || combined_tiles > MAX_TILES
            {
                return true;
            }
            if let Some(r) = obj_ref
                && !self.active.insert(r)
            {
                return true;
            }
            let child_resources = stream.dict().get::<Dict<'_>>(b"Resources");
            let effective_resources = child_resources.as_ref().or(Some(resources));
            let costly = match stream.decoded() {
                Ok(data) => self.inspect_ops(
                    TypedIter::new(&data),
                    child_resources.as_ref(),
                    effective_resources,
                    0.0,
                    combined_tiles,
                    depth + 1,
                ),
                Err(_) => false,
            };
            if let Some(r) = obj_ref {
                self.active.remove(&r);
            }
            if costly {
                return true;
            }
        }
        false
    }
}

/// Parses a PDF dash array into dashes per unit length, returning `None` if
/// the array is excessively long or contains non-finite / negative lengths.
fn dash_density(array: &Array<'_>) -> Option<f64> {
    let mut lengths = Vec::new();
    for value in array.iter::<f64>() {
        if lengths.len() >= MAX_DASH_ARRAY_LEN || !value.is_finite() || value < 0.0 {
            return None;
        }
        lengths.push(value);
    }
    let period: f64 = lengths.iter().sum();
    if period > 0.0 {
        Some(lengths.len().max(2) as f64 / period)
    } else {
        Some(0.0)
    }
}

/// Estimates how many times a tiling pattern repeats across the page, taking
/// into account any `/Matrix` scaling on the pattern dictionary.
fn tiling_multiplier(dict: &Dict<'_>, (pw, ph): (f64, f64)) -> f64 {
    let x_step = dict.get::<f64>(b"XStep").map_or(0.0, f64::abs);
    let y_step = dict.get::<f64>(b"YStep").map_or(0.0, f64::abs);
    if !x_step.is_finite() || !y_step.is_finite() || x_step <= 0.0 || y_step <= 0.0 {
        return 1.0;
    }
    let (scale_x, scale_y) = dict
        .get::<Array<'_>>(b"Matrix")
        .and_then(|matrix| {
            let values: Vec<f64> = matrix.iter::<f64>().take(6).collect();
            if values.len() == 6 && values.iter().all(|v| v.is_finite()) {
                let sx = values[0].hypot(values[1]);
                let sy = values[2].hypot(values[3]);
                (sx > 0.0 && sy > 0.0).then_some((sx, sy))
            } else {
                None
            }
        })
        .unwrap_or((1.0, 1.0));
    let eff_x = x_step * scale_x;
    let eff_y = y_step * scale_y;
    if eff_x <= 0.0 || eff_y <= 0.0 {
        return f64::INFINITY;
    }
    let cols = (pw / eff_x).max(1.0);
    let rows = (ph / eff_y).max(1.0);
    let total = cols * rows;
    if total.is_finite() {
        total
    } else {
        f64::INFINITY
    }
}

/// Resolves a page's `/Resources` dictionary, walking `/Parent` nodes if
/// resources are inherited.
fn page_resources_dict<'a>(page: &Page<'a>) -> Option<Dict<'a>> {
    let mut current = page.raw().clone();
    for _ in 0..MAX_RECURSION_DEPTH {
        if let Some(resources) = current.get::<Dict<'a>>(b"Resources") {
            return Some(resources);
        }
        current = current.get::<Dict<'a>>(b"Parent")?;
    }
    None
}

fn image_too_large(dict: &Dict<'_>) -> bool {
    let width = dict.get::<usize>(b"Width");
    let height = dict.get::<usize>(b"Height");
    if width.is_some_and(|w| w > MAX_IMAGE_SIDE) || height.is_some_and(|h| h > MAX_IMAGE_SIDE) {
        return true;
    }
    if let (Some(w), Some(h)) = (width, height)
        && (w as u64).saturating_mul(h as u64) > MAX_IMAGE_PIXELS
    {
        return true;
    }
    false
}

fn fax_too_wide(dict: &Dict<'_>) -> bool {
    let wide = |parms: &Dict<'_>| {
        parms
            .get::<usize>(b"Columns")
            .is_some_and(|columns| columns > MAX_IMAGE_SIDE)
    };
    dict.get::<Dict<'_>>(b"DecodeParms")
        .is_some_and(|p| wide(&p))
        || dict
            .get::<Array<'_>>(b"DecodeParms")
            .is_some_and(|all| all.iter::<Dict<'_>>().take(8).any(|p| wide(&p)))
}

/// The longer side, in pixels, of the largest image the page draws.
fn largest_image_side(page: &Page<'_>) -> Option<f32> {
    let mut largest: Option<f32> = None;
    let mut ops = page.typed_operations();
    while let Some(op) = ops.next() {
        if let TypedInstruction::XObject(x) = op
            && let Some(stream) = page.resources().get_x_object(x.0)
        {
            let d = stream.dict();
            if let (Some(w), Some(h)) = (d.get::<f32>(b"Width"), d.get::<f32>(b"Height")) {
                largest = Some(largest.unwrap_or(0.0).max(w.max(h)));
            }
        }
    }
    largest
}

/// The PDF's title and author as ComicInfo, when it has either.
fn comic_info(pdf: &Pdf) -> Option<ComicInfo> {
    let meta = pdf.metadata();
    let title = meta.title.as_deref().and_then(text);
    let author = meta.author.as_deref().and_then(text);
    if title.is_none() && author.is_none() {
        return None;
    }
    let mut info = ComicInfo::new();
    info.set("Title", title.as_deref());
    info.set("Writer", author.as_deref());
    Some(info)
}

/// A PDF text string: UTF-16 with a byte-order mark, UTF-8 with one, or
/// otherwise PDFDocEncoding, read as Latin-1 (they differ only in a few
/// punctuation marks).
fn text(bytes: &[u8]) -> Option<String> {
    let s = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_be_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|&b| char::from(b)).collect()
    };
    let s = s.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pdf_text_strings() {
        assert_eq!(text(b"Saga"), Some("Saga".into()));
        assert_eq!(
            text(&[0xFE, 0xFF, 0x00, b'S', 0x30, 0x42]),
            Some("S\u{3042}".into())
        );
        assert_eq!(text(b"  "), None);
        assert_eq!(text(&[0xE9]), Some("\u{e9}".into()));
    }
}
