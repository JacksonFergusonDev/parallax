//! Writes `app/src/api/bindings.ts`: the commands and events the windows use,
//! with the types they carry, taken from the Rust ones. The test fails when
//! the file no longer matches; `just bindings` rewrites it, and then `tsc`
//! points at whatever in the windows needs to follow.
//!
//! It can't check what isn't typed in the Rust: reading stats saved by an older
//! version are sent as they were saved, `setting_get` and `setting_set` take any
//! text as a key, and [`reader_events`](crate::reader_events) reach readers as page
//! events.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io;
use std::path::Path;

use parallax_core::settings::Allowed;
use parallax_library::OnOff;
use parallax_metadata::comics::Catalog;

use specta::datatype::{
    DataType, Fields, Generic, NamedDataType, NamedReference, NamedReferenceType, Primitive,
    Reference,
};
use specta::{FormatError, Type, Types};
use specta_serde::{Phase, PhasesFormat, select_phase_datatype};
use specta_typescript::{Error, Exporter, Typescript, collect_references, define, primitives};
use specta_util::Remapper;
use tauri_specta::{Builder, BuilderConfiguration, Command, LanguageExt};

use crate::events::Event;
use crate::{
    covers, menu, metadata, preferences, reader, search, theme, typed_commands, updates, upkeep,
    watch,
};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/api/bindings.ts");
const HEADER: &str =
    "// Generated from the Rust types by app/src-tauri/src/bindings.rs; don't edit.
// Run `just bindings` after changing a command, an event or a type they use.";

const CHANNEL: &str = "Channel";

/// What the windows call types whose own name is taken or says too little
/// outside its crate.
const NAMES: &[(&str, &str)] = &[
    ("parallax_app_lib::highlights::Listed", "Highlight"),
    (
        "parallax_app_lib::library_book::DeviceBookView",
        "DeviceBook",
    ),
    ("parallax_app_lib::menu::ItemState", "MenuItemState"),
    ("parallax_app_lib::preferences::Changed", "SettingChange"),
    ("parallax_app_lib::reader::HighlightInput", "HighlightDraft"),
    ("parallax_app_lib::search::Activity", "IndexActivity"),
    ("parallax_app_lib::updates::Available", "UpdateInfo"),
    ("parallax_app_lib::updates::Progress", "UpdateProgress"),
    (
        "parallax_core::duplicates::DeviceGroup",
        "DeviceDuplicateGroup",
    ),
    (
        "parallax_core::duplicates::LibraryGroup",
        "LibraryDuplicateGroup",
    ),
    ("parallax_core::duplicates::Reason", "DuplicateReason"),
    ("parallax_core::enhance::Details", "ComicDetails"),
    ("parallax_core::goodreads::Book", "GoodreadsBook"),
    ("parallax_core::goodreads::Conflict", "GoodreadsConflict"),
    ("parallax_core::goodreads::Edit", "GoodreadsEdit"),
    (
        "parallax_core::goodreads::ExportSummary",
        "GoodreadsExportSummary",
    ),
    ("parallax_core::goodreads::Field", "GoodreadsField"),
    ("parallax_core::goodreads::FieldChange", "GoodreadsChange"),
    ("parallax_core::goodreads::ImportPlan", "GoodreadsPlan"),
    ("parallax_core::goodreads::ImportReport", "GoodreadsReport"),
    ("parallax_core::goodreads::LibraryMatch", "GoodreadsMatch"),
    ("parallax_core::goodreads::MissingBook", "GoodreadsMissing"),
    (
        "parallax_core::goodreads::MissingPick",
        "GoodreadsMissingPick",
    ),
    ("parallax_core::goodreads::OnShelf", "GoodreadsShelfEntry"),
    ("parallax_core::goodreads::Pick", "GoodreadsPick"),
    (
        "parallax_core::goodreads::Resolutions",
        "GoodreadsResolutions",
    ),
    ("parallax_core::goodreads::Series", "GoodreadsSeries"),
    ("parallax_core::goodreads::Shelf", "GoodreadsShelf"),
    (
        "parallax_core::goodreads::ShelfSummary",
        "GoodreadsShelfSummary",
    ),
    ("parallax_core::goodreads_insights::Count", "GoodreadsCount"),
    (
        "parallax_core::goodreads_insights::Insights",
        "GoodreadsInsights",
    ),
    ("parallax_core::health::Check", "CheckKind"),
    ("parallax_core::highlights::Exported", "HighlightsExported"),
    ("parallax_core::highlights::Format", "HighlightFormat"),
    ("parallax_core::kobo::upkeep::Health", "KoboHealth"),
    ("parallax_core::kobo::upkeep::History", "DeviceHistory"),
    ("parallax_covers::Candidate", "CoverCandidate"),
    ("parallax_device::DeviceBook", "DeviceBookFields"),
    ("parallax_dictionary::LookupResult", "DictionaryLookup"),
    ("parallax_dictionary::PosGroup", "DictionaryPosGroup"),
    ("parallax_dictionary::Sense", "DictionarySense"),
    ("parallax_library::book::Book", "StoredBook"),
    ("parallax_library::format::Direction", "PageDirection"),
    ("parallax_library::format::Format", "StoredFormat"),
    ("parallax_library::format::Kind", "BookKind"),
    ("parallax_library::highlights::Highlight", "HighlightFields"),
    ("parallax_library::highlights::Source", "HighlightSource"),
    ("parallax_search::excerpt::Part", "SnippetPart"),
    ("parallax_search::Info", "SearchInfo"),
    ("parallax_search::LowSpace", "SearchLowSpace"),
    ("parallax_search::Options", "SearchOptions"),
    ("parallax_search::Results", "SearchResults"),
];

/// Every [`Event`]. A window can't listen for one that's missing here.
fn events(types: &mut Types) -> Vec<(&'static str, DataType)> {
    fn event<T: Type>(event: &Event<T>, types: &mut Types) -> (&'static str, DataType) {
        (event.name, T::definition(types))
    }
    vec![
        event(&covers::UPSCALE_PROGRESS, types),
        event(&menu::COMMAND, types),
        event(&metadata::ENHANCE_PROGRESS, types),
        event(&preferences::CHANGED, types),
        event(&preferences::READER_CHANGED, types),
        event(&reader::HIGHLIGHTS_CHANGED, types),
        event(&search::CHANGED, types),
        event(&theme::CHANGED, types),
        event(&updates::AVAILABLE, types),
        event(&updates::PROGRESS, types),
        event(&upkeep::CHECK_PROGRESS, types),
        event(&watch::FOUND, types),
    ]
}

/// The types as serde sends and reads them, without declaring Tauri's own.
struct Wire;

impl specta::Format for Wire {
    fn map_types<'a>(&'a self, types: &'a Types) -> Result<Cow<'a, Types>, FormatError> {
        let mut types = PhasesFormat.map_types(types)?;
        types.to_mut().for_each_named_mut(|declared| {
            match declared.name.as_ref() {
                "TAURI_CHANNEL" => declared.name = CHANNEL.into(),
                "TAURI_RESPONSE" => declared.name = "ArrayBuffer".into(),
                // Written in full, as specta also says each side lacks the
                // other, which stops TypeScript telling them apart.
                "Result" if declared.module_path.starts_with("std") => {}
                _ => return,
            }
            declared.ty = None;
        });
        Ok(types)
    }

    fn map_type<'a>(
        &'a self,
        types: &'a Types,
        dt: &'a DataType,
    ) -> Result<Cow<'a, DataType>, FormatError> {
        PhasesFormat.map_type(types, dt)
    }
}

/// Writes `bindings.ts` into a string.
struct Bindings<'a>(&'a mut String);

impl LanguageExt for Bindings<'_> {
    type Error = Error;

    fn export(self, config: &BuilderConfiguration, _: &Path) -> Result<(), Error> {
        let mut types = config.types.clone();
        let events = events(&mut types);
        narrow(&mut types)?;
        let mut types = numbers()
            .remap_types(types)
            .format(&Wire)
            .map_err(io::Error::other)?;
        name_directions(&mut types, &config.commands, &events)?;
        rename(&mut types)?;
        brand(&mut types);
        *self.0 = write(&types, &config.commands, &events)?;
        Ok(())
    }
}

/// Fields kept as text by a crate that doesn't know the type they're written
/// from, and that type.
fn narrow(types: &mut Types) -> Result<(), Error> {
    let mut fields = vec![(
        "parallax_app_lib::preferences::Changed",
        "key",
        define("SettingKey").into(),
    )];
    types.for_each_named_mut(|declared| {
        let rust = format!("{}::{}", declared.module_path, declared.name);
        if let Some(DataType::Struct(body)) = &mut declared.ty
            && let Fields::Named(named) = &mut body.fields
        {
            for (name, field) in &mut named.fields {
                if let Some(found) = fields.iter().position(|(r, n, _)| *r == rust && n == name) {
                    field.ty = Some(fields.remove(found).2);
                }
            }
        }
    });
    if fields.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!("narrow() has fields that are gone: {fields:?}")).into())
    }
}

/// JSON has one kind of number, and the windows see it as one. Left alone,
/// specta refuses 64-bit integers, which could be too big for JavaScript, and
/// makes every float nullable, as serde writes NaN as null. Nothing here is
/// that big, or NaN.
fn numbers() -> Remapper {
    [Primitive::f32, Primitive::f64].into_iter().fold(
        Remapper::new().dangerous_bigints_as_number(),
        |remapper, float| remapper.rule(float.into(), Primitive::i32.into()),
    )
}

fn exporter() -> Exporter {
    Typescript::default().into()
}

/// `dt` in TypeScript, as the app sends it or takes it.
fn render(types: &Types, dt: &DataType, phase: Phase) -> Result<String, Error> {
    // A channel is an argument, but what goes through it is the app's to send.
    if let Some((channel, [(_, event)])) = named(types, dt)
        && channel.name == CHANNEL
    {
        let event = render(types, event, Phase::Serialize)?;
        return Ok(format!("{CHANNEL}<{event}>"));
    }
    if let DataType::Nullable(inner) = dt {
        return Ok(format!("{} | null", render(types, inner, phase)?));
    }
    let dt = select_phase_datatype(&numbers().remap_dt(dt.clone()), types, phase);
    primitives::reference(&exporter(), types, &dt)
}

/// The declaration `dt` refers to, and its type arguments.
fn named<'a>(
    types: &'a Types,
    dt: &'a DataType,
) -> Option<(&'a NamedDataType, &'a [(Generic, DataType)])> {
    let DataType::Reference(Reference::Named(reference)) = dt else {
        return None;
    };
    let NamedReferenceType::Reference { generics, .. } = &reference.inner else {
        return None;
    };
    Some((types.get(reference)?, generics))
}

/// The declarations `render` needs, and those they need in turn.
fn needed(
    types: &Types,
    render: impl FnOnce() -> Result<String, Error>,
) -> Result<Vec<&NamedDataType>, Error> {
    let (rendered, references) = collect_references(render);
    rendered?;
    let mut waiting: Vec<_> = references.into_iter().collect();
    let mut found: Vec<&NamedDataType> = Vec::new();
    while let Some(reference) = waiting.pop() {
        let Some(declared) = types.get(&reference).filter(|d| d.ty.is_some()) else {
            continue;
        };
        if found.iter().any(|known| std::ptr::eq(*known, declared)) {
            continue;
        }
        found.push(declared);
        let (rendered, references) = collect_references(|| {
            primitives::export(&exporter(), types, [declared].into_iter(), "")
        });
        rendered?;
        waiting.extend(references);
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// serde can read more than it writes, such as a field that may be left out,
/// so specta makes two of most types. Calls a type by its own name where a
/// window only gets it or only sends it, and adds `Input` to what it sends
/// where it does both.
fn name_directions(
    types: &mut Types,
    commands: &[Command],
    events: &[(&str, DataType)],
) -> Result<(), Error> {
    let used: HashSet<String> = needed(types, || write_windows(types, commands, events))?
        .into_iter()
        .map(|declared| declared.name.to_string())
        .collect();
    types.for_each_named_mut(|declared| {
        let name = declared.name.to_string();
        if let Some(name) = name.strip_suffix("_Serialize") {
            declared.name = name.to_owned().into();
        } else if let Some(name) = name.strip_suffix("_Deserialize") {
            let both = used.contains(&format!("{name}_Serialize"));
            declared.name = format!("{name}{}", if both { "Input" } else { "" }).into();
        }
    });
    Ok(())
}

fn rename(types: &mut Types) -> Result<(), Error> {
    let mut unused: Vec<_> = NAMES.iter().map(|(rust, _)| *rust).collect();
    types.for_each_named_mut(|declared| {
        for (rust, name) in NAMES {
            let (module, known) = rust.rsplit_once("::").unwrap_or_default();
            if declared.module_path != module {
                continue;
            }
            if let Some(direction @ ("" | "Input")) = declared.name.strip_prefix(known) {
                declared.name = format!("{name}{direction}").into();
                unused.retain(|unused| unused != rust);
                break;
            }
        }
    });
    if unused.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!("NAMES has types no window sees: {unused:?}")).into())
    }
}

/// Marks each type that's only text, a number or a flag by another name, as the ids
/// are. To TypeScript an alias is the same as what it stands for, so without
/// this a window could still pass one kind of id for another.
fn brand(types: &mut Types) {
    types.for_each_named_mut(|declared| {
        // Times stay plain text: a window only shows them and compares them.
        if declared.name == "Timestamp" {
            return;
        }
        let Some(DataType::Struct(body)) = &declared.ty else {
            return;
        };
        let Fields::Unnamed(wrapped) = &body.fields else {
            return;
        };
        let [only] = wrapped.fields.as_slice() else {
            return;
        };
        let Some(DataType::Primitive(primitive)) = only.ty.as_ref().map(underneath) else {
            return;
        };
        let plain = match primitive {
            Primitive::str | Primitive::char => "string",
            Primitive::bool => "boolean",
            _ => "number",
        };
        let branded = format!("{plain} & Brand<\"{}\">", declared.name);
        declared.ty = Some(define(branded).into());
    });
}

/// What `dt` is written as: specta describes `String` as a reference to text.
fn underneath(dt: &DataType) -> &DataType {
    match dt {
        DataType::Reference(Reference::Named(NamedReference {
            inner: NamedReferenceType::Inline { dt, .. },
            ..
        })) => dt,
        _ => dt,
    }
}

fn write(
    types: &Types,
    commands: &[Command],
    events: &[(&str, DataType)],
) -> Result<String, Error> {
    let windows = || write_windows(types, commands, events);
    let declarations = needed(types, windows)?;
    if let Some(pair) = declarations
        .windows(2)
        .find(|pair| pair[0].name == pair[1].name)
    {
        let [a, b] = [pair[0], pair[1]].map(|d| format!("{}::{}", d.module_path, d.name));
        return Err(io::Error::other(format!("{a} and {b} need different names in NAMES")).into());
    }
    let declarations = primitives::export(&exporter(), types, declarations.into_iter(), "")?;
    Ok(format!("{HEADER}\n\n{}\n{declarations}", windows()?)
        // specta keeps the space doc comments start with, after its own, and
        // ends a line with one before a documented variant.
        .replace("/**  ", "/** ")
        .replace(" *  ", " * ")
        .replace(" \n", "\n"))
}

/// What windows can call and listen for, and the settings there are.
fn write_windows(
    types: &Types,
    commands: &[Command],
    events: &[(&str, DataType)],
) -> Result<String, Error> {
    let mut out = format!("import type {{ {CHANNEL} }} from \"@tauri-apps/api/core\";\n\n");
    out += "/** A Rust result inside an answer. A command's own failure rejects instead. */\n";
    out += "export type Result<T, E> = { Ok: T } | { Err: E };\n\n";
    out += "declare const brand: unique symbol;\n\n";
    out += "/** Tells apart types that are the same text or number underneath. */\n";
    out += "export type Brand<Name extends string> = { readonly [brand]: Name };\n\n";
    out += "/** Each command's arguments and answer. */\nexport interface Commands {\n";
    for command in commands {
        let mut args = Vec::new();
        for arg in &command.args {
            // Tauri reads a missing argument as `None`.
            let optional = matches!(arg.ty, DataType::Nullable(_));
            let ty = render(types, &arg.ty, Phase::Deserialize)?;
            args.push(format!(
                "{}{}: {ty}",
                arg.name,
                if optional { "?" } else { "" }
            ));
        }
        let args = if args.is_empty() {
            "Record<string, never>".to_owned()
        } else {
            format!("{{ {} }}", args.join("; "))
        };
        let result = match &command.result {
            Some(result) => render(types, answer(types, result), Phase::Serialize)?,
            None => "null".to_owned(),
        };
        let result = if result == "null" { "void" } else { &result };
        let _ = writeln!(
            out,
            "\t{}: {{ args: {args}; result: {result} }};",
            command.name
        );
    }
    out += "}\n\n/** What each event carries. */\nexport interface Events {\n";
    for (name, payload) in events {
        let payload = render(types, payload, Phase::Serialize)?;
        let _ = writeln!(out, "\t\"{name}\": {payload};");
    }
    out += "}\n\n/** What each setting is saved as. No value means its default. */\n";
    out += "export interface SettingValues {\n";
    for setting in preferences::generics() {
        let _ = writeln!(out, "\t\"{}\": {};", setting.key, values(setting.allowed));
    }
    out += "}\n\n/** The settings `setting_get` and `setting_set` take. */\n";
    out += "export type SettingKey = keyof SettingValues;\n";
    out += "\n/** What each comic catalogue is called, and the scheme of a book's link to it. */\n";
    out += "export interface Catalogs {\n";
    for catalog in Catalog::ALL {
        let _ = writeln!(
            out,
            "\t{}: {{ name: \"{}\"; scheme: \"{}\" }};",
            serde_json::to_value(catalog)
                .map_err(io::Error::from)?
                .as_str()
                .unwrap_or_default(),
            catalog.label(),
            catalog.scheme()
        );
    }
    out += "}\n";
    Ok(out)
}

/// The values a setting is saved with, in TypeScript.
fn values(allowed: Allowed) -> String {
    let one_of = |values: &[&str]| {
        let quoted: Vec<_> = values.iter().map(|v| format!("\"{v}\"")).collect();
        quoted.join(" | ")
    };
    match allowed {
        Allowed::OnUnlessOff => one_of(&["off"]),
        Allowed::OffUnlessOn => one_of(&["on"]),
        Allowed::OnOrOff { .. } => one_of(&[OnOff::On.as_str(), OnOff::Off.as_str()]),
        Allowed::OneOf(values) => one_of(values),
        // Typed or picked, and checked when it's saved.
        Allowed::Integer(..) | Allowed::Text(_) | Allowed::Reader => "string".to_owned(),
    }
}

/// What a command answers when it succeeds: a failure rejects instead.
fn answer<'a>(types: &'a Types, result: &'a DataType) -> &'a DataType {
    match named(types, result) {
        Some((declared, [(_, ok), _])) if declared.name == "Result" => ok,
        _ => result,
    }
}

#[test]
fn types_are_branded_as_what_they_hold() {
    #[derive(Type)]
    struct Text(#[expect(dead_code)] String);
    #[derive(Type)]
    struct Letter(#[expect(dead_code)] char);
    #[derive(Type)]
    struct Flag(#[expect(dead_code)] bool);
    #[derive(Type)]
    struct Whole(#[expect(dead_code)] u32);
    #[derive(Type)]
    struct Several(#[expect(dead_code)] Vec<u32>);

    let mut types = Types::default()
        .register::<Text>()
        .register::<Letter>()
        .register::<Flag>()
        .register::<Whole>()
        .register::<Several>();
    brand(&mut types);
    let written = primitives::export(&exporter(), &types, types.iter_sorted(), "").unwrap();
    for declared in [
        "type Text = string & Brand<\"Text\">",
        "type Letter = string & Brand<\"Letter\">",
        "type Flag = boolean & Brand<\"Flag\">",
        "type Whole = number & Brand<\"Whole\">",
        "type Several = number[]",
    ] {
        assert!(written.contains(declared), "no `{declared}` in:\n{written}");
    }
}

#[test]
fn the_windows_types_match_the_commands() {
    let mut bindings = String::new();
    Builder::<tauri::Wry>::new()
        .commands(typed_commands())
        .export(Bindings(&mut bindings), PATH)
        .unwrap();
    if std::env::var_os("PARALLAX_WRITE_BINDINGS").is_some() {
        return std::fs::write(PATH, &bindings).unwrap();
    }
    let saved = std::fs::read_to_string(PATH).unwrap_or_default();
    // Git may check the file out with Windows line endings.
    assert!(
        saved.replace("\r\n", "\n") == bindings,
        "app/src/api/bindings.ts is out of date. Run `just bindings`, then fix what `pnpm --dir app typecheck` reports."
    );
}
