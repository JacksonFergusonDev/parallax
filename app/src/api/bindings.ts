// Generated from the Rust types by app/src-tauri/src/bindings.rs; don't edit.
// Run `just bindings` after changing a command, an event or a type they use.

import type { Channel } from "@tauri-apps/api/core";

/** A Rust result inside an answer. A command's own failure rejects instead. */
export type Result<T, E> = { Ok: T } | { Err: E };

declare const brand: unique symbol;

/** Tells apart types that are the same text or number underneath. */
export type Brand<Name extends string> = { readonly [brand]: Name };

/** Each command's arguments and answer. */
export interface Commands {
	show_window: { args: Record<string, never>; result: void };
	about_info: { args: Record<string, never>; result: AboutInfo };
	about_open_repository: { args: Record<string, never>; result: void };
	list_devices: { args: Record<string, never>; result: DeviceInfo[] };
	kindle_email_settings: { args: Record<string, never>; result: EmailSettingsView };
	kindle_email_settings_set: { args: { update: EmailSettingsUpdate }; result: void };
	kindle_email_send: { args: { progress?: Channel<Progress> | null; ids: BookId[] }; result: SendOutcome[] };
	library_list: { args: Record<string, never>; result: ListedBookSummary[] };
	library_book_detail: { args: { id: BookId }; result: BookDetail };
	library_import: { args: { progress?: Channel<BookProgress> | null; paths: string[]; comicFolder?: boolean | null }; result: ImportResult[] };
	library_review: { args: { ids: BookId[] }; result: Review };
	library_update: { args: { id: BookId; edit: MetadataEdit }; result: LibraryBook };
	library_set_comic_kind: { args: { id: BookId; kind: BookKind; direction: PageDirection }; result: LibraryBook };
	library_comic_spreads: { args: { id: BookId }; result: number };
	library_remove: { args: { ids: BookId[]; progress?: Channel<BookProgress> | null }; result: void };
	goodreads_plan: { args: { path: string }; result: GoodreadsPlan };
	goodreads_import: { args: { path: string; resolutions: GoodreadsResolutions }; result: GoodreadsReport };
	goodreads_matches: { args: Record<string, never>; result: Partial<{ [key in BookId]: GoodreadsMatch }> };
	goodreads_edit: { args: { goodreadsId: string; edit: GoodreadsEdit }; result: GoodreadsBook };
	goodreads_insights: { args: Record<string, never>; result: GoodreadsInsights };
	library_snapshots: { args: Record<string, never>; result: Snapshot[] };
	library_restore: { args: { file: string }; result: SnapshotRestore };
	device_backups: { args: { mount: DeviceAddress }; result: BackupInfo[] };
	device_restore: { args: { mount: DeviceAddress; file: string }; result: RestoreOutcome };
	books_on_device: { args: { mount: DeviceAddress }; result: OnDevice[] };
	device_books: { args: { mount: DeviceAddress }; result: DeviceBook[] };
	remove_from_device: { args: { progress?: Channel<BookProgress> | null; mount: DeviceAddress; contentIds: ContentId[]; expectedSerial?: DeviceSerial | null }; result: RemoveOutcome[] };
	update_books: { args: { progress?: Channel<Progress> | null; mount: DeviceAddress; ids: BookId[] }; result: SendOutcome[] };
	tidy_device: { args: { mount: DeviceAddress }; result: number };
	device_history: { args: { mount: DeviceAddress }; result: DeviceHistory };
	send_books: { args: { progress?: Channel<Progress> | null; mount: DeviceAddress; ids: BookId[]; collection?: string | null }; result: Sent };
	comic_transfer_estimate: { args: { mount: DeviceAddress; ids: BookId[] }; result: TransferEstimate | null };
	import_from_device: { args: { progress?: Channel<BookProgress> | null; mount: DeviceAddress; contentIds?: ContentId[] | null }; result: DeviceImportOutcome[] };
	calibre_default_library: { args: Record<string, never>; result: string | null };
	reading_stats: { args: { mount?: DeviceAddress | null }; result: SavedStats | null };
	genres_plan: { args: { mount?: DeviceAddress | null }; result: TidyPlan };
	genres_apply: { args: { mount?: DeviceAddress | null; choice: TidyChoice }; result: TidyResult };
	calibre_preview: { args: { path: string }; result: CalibrePreview };
	calibre_import: { args: { progress?: Channel<BookProgress> | null; path: string }; result: CalibreImportOutcome[] };
	library_duplicates: { args: Record<string, never>; result: LibraryDuplicateGroup[] };
	enhance_propose: { args: { ids: BookId[]; mount?: DeviceAddress | null; metronIssue?: number | null }; result: Proposal[] };
	open_metadata_source: { args: { url: string }; result: void };
	kobo_health: { args: { mount: DeviceAddress }; result: KoboHealth };
	library_check: { args: Record<string, never>; result: Finding[] };
	library_repair: { args: { ids: BookId[] }; result: LibraryBook[] };
	tune_up_start: { args: Record<string, never>; result: Started };
	tune_up_save: { args: { accepted: Accepted[]; snapshot?: boolean | null }; result: LibraryBook[] };
	annotations_list: { args: { id: BookId }; result: Annotation[] };
	annotations_export: { args: { id: BookId; format: AnnotationFormat; path: string }; result: number };
	highlights_list: { args: Record<string, never>; result: Highlight[] };
	highlights_export: { args: { format: HighlightFormat; path: string; keys?: string[] | null }; result: HighlightsExported };
	book_highlights: { args: { id: BookId }; result: ReaderHighlight[] };
	device_report: { args: { mount: DeviceAddress; path: string }; result: void };
	clean_images: { args: { mount: DeviceAddress }; result: [number, number] };
	merge_collections: { args: { mount: DeviceAddress }; result: number };
	set_reading_status: { args: { mount: DeviceAddress; contentIds: ContentId[]; status: ReadStatus; resetPosition: boolean; resetTime: boolean }; result: number };
	set_reading_layout: { args: { mount: DeviceAddress; contentIds: ContentId[] }; result: number };
	library_export: { args: { progress?: Channel<BookProgress> | null; ids: BookId[]; destination: string; request: ExportRequest }; result: Exported[] };
	archive_settings: { args: { path: string }; result: number };
	archive_use_settings: { args: { path: string }; result: number };
	kobo_firmware_check: { args: { mount: DeviceAddress }; result: FirmwareUpdate | null };
	watch_folder_added: { args: { paths: string[] }; result: void };
	enhance_apply: { args: { accepted: Accepted[] }; result: LibraryBook[] };
	setting_get: { args: { key: string }; result: string | null };
	setting_set: { args: { key: string; value?: string | null }; result: void };
	settings_all: { args: Record<string, never>; result: { [key in string]: string | null } };
	settings_reset: { args: Record<string, never>; result: void };
	backup_settings: { args: Record<string, never>; result: BackupSettings };
	backup_settings_set: { args: { policy: BackupPolicyInput }; result: BackupSettings };
	backup_delete_all: { args: Record<string, never>; result: BackupSettings };
	show_folder: { args: { folder: Folder }; result: void };
	reader_settings_get: { args: Record<string, never>; result: ReaderSettings };
	reader_settings_set: { args: { settings: ReaderSettingsInput }; result: void };
	menu_state: { args: { items: { [key in string]: MenuItemState } }; result: void };
	update_available: { args: Record<string, never>; result: UpdateInfo | null };
	update_install: { args: Record<string, never>; result: void };
	update_skip: { args: { version: string }; result: void };
	open_help: { args: { page: string }; result: void };
	device_duplicates: { args: { mount: DeviceAddress }; result: DeviceDuplicateGroup[] };
	dismiss_duplicates: { args: { key: string; mount?: DeviceAddress | null }; result: void };
	list_collections: { args: { mount: DeviceAddress }; result: Collection[] };
	change_collections: { args: { mount: DeviceAddress; changes: CollectionChange[] }; result: void };
	folder_groups: { args: { mount: DeviceAddress }; result: FolderGroup[] };
	reconcile_device: { args: { mount: DeviceAddress }; result: Reconciled };
	rules_list: { args: Record<string, never>; result: Rule[] };
	rules_save: { args: { id?: RuleId | null; rule: RuleDraft }; result: Rule };
	rules_delete: { args: { id: RuleId }; result: void };
	rules_preview: { args: { mount: DeviceAddress }; result: PlannedCollection[] };
	rules_apply: { args: { mount: DeviceAddress }; result: number };
	eject_device: { args: { mount: DeviceAddress }; result: void };
	cover_search: { args: { id: BookId }; result: CoverCandidate[] };
	cover_set_url: { args: { id: BookId; url: string }; result: LibraryBook };
	cover_set_file: { args: { id: BookId; path: string }; result: LibraryBook };
	cover_reset: { args: { id: BookId }; result: LibraryBook };
	cover_info: { args: { id: BookId }; result: CoverInfo | null };
	cover_upscale_available: { args: Record<string, never>; result: boolean };
	cover_upscale_tiles: { args: { ids: BookId[] }; result: number };
	cover_upscale_preview: { args: { id: BookId; detailed: boolean }; result: UpscalePreview | null };
	cover_upscale_apply: { args: { id: BookId; run: number }; result: LibraryBook };
	cover_upscale_cancel: { args: Record<string, never>; result: void };
	cover_upscale_cancel_detailed: { args: Record<string, never>; result: void };
	cover_colors: { args: { paths: string[] }; result: ([number, number, number] | null)[] };
	reader_open: { args: { id: BookId; place?: ReaderPlaceInput | null }; result: void };
	reader_book: { args: { speechAvailable: boolean }; result: ReaderBook };
	reader_entry: { args: { name: string }; result: ArrayBuffer };
	reader_save_position: { args: { position: ReaderPositionInput }; result: void };
	reader_save_settings: { args: { settings: ReaderSettingsInput }; result: void };
	reader_highlights: { args: Record<string, never>; result: StoredHighlight[] };
	reader_save_highlight: { args: { id?: HighlightId | null; highlight: HighlightDraft }; result: ReaderHighlight };
	reader_delete_highlight: { args: { id: HighlightId }; result: void };
	reader_define: { args: { query: string }; result: DictionaryLookup | null };
	search_books: { args: { query: string; options?: SearchOptions | null }; result: SearchResults };
	search_activity: { args: Record<string, never>; result: IndexActivity };
	search_pause: { args: { paused: boolean }; result: void };
	search_info: { args: Record<string, never>; result: SearchInfo };
	search_set_enabled: { args: { enabled: boolean }; result: SearchInfo };
}

/** What each event carries. */
export interface Events {
	"upscale-progress": UpscaleProgress;
	"menu-command": string;
	"enhance-progress": ImportProgress;
	"setting-changed": SettingChange;
	"reader-settings-changed": ReaderSettings;
	"highlights-changed": null;
	"search-index": IndexActivity;
	"app-theme-changed": AppTheme;
	"update-available": UpdateInfo;
	"update-progress": UpdateProgress;
	"check-progress": ImportProgress;
	"watch-folder-found": string[];
}

/** What each setting is saved as. No value means its default. */
export interface SettingValues {
	"theme": "light" | "dark" | "sepia" | "mist" | "pine" | "dusk" | "contrast";
	"open_view": "reading" | "last";
	"last_view": "library" | "device" | "reading";
	"reader_windows": "one";
	"library_saved_searches": "on";
	"saved_searches": string;
	"export_options": string;
	"setup": "started" | "skipped" | "done";
	"kobo_notices": string;
	"updates_auto": "off";
	"updates_download": "on";
	"updates_skipped": string;
	"google_books_key": string;
	"metron_token": string;
	"review_on_add": "off";
	"watch_folder": string;
	"watch_folder_trash": "on";
	"search_inside": "on" | "off";
	"comics_kind": "comic";
	"kobo_series": "off";
	"kobo_rules": "off";
	"kobo_positions": "off";
	"kobo_reader_sync": "off";
	"kobo_firmware_check": "on";
	"eject_after_send": "on";
	"kobo_layout": "on";
	"kobo_layout_font": string;
	"kobo_layout_size": string;
	"kobo_layout_line_height": "1.0" | "1.05" | "1.07" | "1.1" | "1.2" | "1.35" | "1.5" | "1.7" | "1.8" | "2.0" | "2.2" | "2.4" | "2.6" | "2.8" | "3.0";
	"kobo_layout_margins": string;
	"kobo_layout_alignment": "left" | "justify";
	"kepub_hyphenation": "on" | "off";
	"kepub_smart_punctuation": "on";
	"kepub_fullscreen_fixes": "on";
	"kepub_css": string;
	"kindle_page_numbers": "off";
	"kindle_free_from_photos": "off";
	"kindle_email_to": string;
	"smtp_host": string;
	"smtp_port": string;
	"smtp_user": string;
	"smtp_from": string;
	"smtp_security": "tls";
	"comic_spreads": "keep_whole" | "whole_then_halves";
	"comic_crop": "on";
	"comic_autocontrast": "on";
	"comic_upscale": "on";
	"comic_dither": "off";
	"comic_colour_separation": "0" | "50" | "75" | "125" | "150" | "200";
	"comic_colour_contrast": "off";
	"comic_midtone_darkening": "0" | "50" | "75" | "125" | "150" | "200";
}

/** The settings `setting_get` and `setting_set` take. */
export type SettingKey = keyof SettingValues;

/** What each comic catalogue is called, and the scheme of a book's link to it. */
export interface Catalogs {
	mangainfo: { name: "Mangainfo"; scheme: "mangainfo-url" };
	metron: { name: "Metron"; scheme: "metron-url" };
}

export type AboutInfo = {
	version: string,
	theme: AppTheme,
};

/** What the user accepted for one book. */
export type Accepted = {
	book_id: BookId,
	authors?: string[],
	author_sources?: Recorded<MetadataSource>[],
	series?: [string, string | null] | null,
	genres: string[],
	details?: ComicDetailsInput | null,
	record?: CatalogRecordInput | null,
	series_source?: Recorded<MetadataSource> | null,
	genre_sources?: { [key in string]: Recorded<MetadataSource>[] },
	details_source?: Recorded<MetadataSource> | null,
};

/** A highlight, note or bookmark copied from a device. */
export type Annotation = {
	/** The device's id for it (Kobo `BookmarkID`). */
	id: string,
	device_serial: DeviceSerial,
	/** The make of device it was copied from. */
	source: DeviceKind,
	kind: AnnotationKind,
	text: string | null,
	note: string | null,
	chapter: string | null,
	/** Reading order within the book. */
	position: number,
	created: Timestamp | null,
	modified: Timestamp | null,
	/** False once it's been deleted on the device. */
	on_device: boolean,
};

/** What a book's annotations can be saved as. */
export type AnnotationFormat = "markdown" | "json";

/** What an annotation made on a device is. */
export type AnnotationKind = "highlight" | "note" |
/** A marked page, called a dogear on a Kobo. */
"bookmark" |
/** Handwriting or a drawing made with a stylus. */
"markup";

/** The whole app's appearance. Readers follow it unless they choose otherwise. */
export type AppTheme =
/** Light or dark as macOS is. */
"system" | "light" | "dark" | "sepia" | "mist" | "pine" | "dusk" |
/** Stronger text and borders, light or dark as macOS is. */
"contrast";

export type AuthorCount = {
	name: string,
	read: number,
	/** On any shelf. */
	books: number,
	/** Your average for their books you rated. */
	average: number | null,
};

export type Backlog = {
	books: number,
	/** Already in your library, ready to read. */
	in_library: number,
	pages: number,
	/** Median days since the books were added. */
	median_age_days: number | null,
	/** The one waiting longest. */
	oldest: string | null,
	/** At the last 12 months' pace of dated reads. */
	years_to_clear: number | null,
	/** Dated reads in the last 12 months. */
	read_last_year: number,
};

/** What's known about a backup, newest first in [`KoboDevice::backups`]. */
export type BackupInfo = {
	file: string,
	at: string,
	/** The change this backup was taken before. Empty when nothing recorded it. */
	entries: LogEntry[],
	/** Book files that change removed, still held on this computer. */
	removed_files: number,
	db_version: number | null,
	/** Why this backup can't be put back; `None` when it can. */
	blocked: string | null,
};

/** How much of the Kobo's history is kept on this computer. */
export type BackupPolicy = {
	keep: Keep,
	/**
	 * The most the whole backup folder may take, or `None` for no limit.
	 * The oldest backups go first, but each Kobo's newest one always stays,
	 * so the folder can be over the limit when that alone is bigger.
	 */
	max_bytes: number | null,
};

/** How much of the Kobo's history is kept on this computer. */
export type BackupPolicyInput = {
	keep?: Keep,
	/**
	 * The most the whole backup folder may take, or `None` for no limit.
	 * The oldest backups go first, but each Kobo's newest one always stays,
	 * so the folder can be over the limit when that alone is bigger.
	 */
	max_bytes?: number | null,
};

export type BackupSettings = {
	policy: BackupPolicy,
	/** What the backup folder takes now. */
	used_bytes: number,
};

/**
 * Heavy and detail-only fields loaded on demand when a book's details panel
 * opens.
 */
export type BookDetail = {
	contributors: Contributor[] | null,
	language: string | null,
	publisher: string | null,
	published: string | null,
	description: string | null,
	identifiers: Identifier[],
	metadata_origins?: Partial<{ [key in MetadataField]: MetadataOrigin }>,
	words: number | null,
};

/** The file format books are exported in. Comics stay CBZ either way. */
export type BookFormat =
/** Standard EPUB, which any reader and app opens. */
"epub" |
/** Kobo's KEPUB, converted as books sent to a Kobo are. */
"kepub";

export type BookHit = {
	book_id: BookId,
	title: string,
	authors: string[],
	/** Passages that match, of which `passages` shows some. */
	matches: number,
	passages: Passage[],
};

/** A book in the library. */
export type BookId = number & Brand<"BookId">;

/** What the user thinks of it as, for filtering and defaults. */
export type BookKind = "book" | "comic" | "manga";

export type BookProgress = {
	completed: number,
	total: number,
	title: string | null,
	/** How much of the book being removed has been saved for undo. */
	file_fraction?: number,
};

/**
 * The fields the library window needs to render, search, filter and sort
 * books, leaving long detail-only fields (descriptions, identifiers,
 * contributors, publisher, language, publication date, word count) out of the
 * bulk `library_list` payload until a book is selected.
 */
export type BookSummary = {
	id: BookId,
	title: string,
	authors: string[],
	series: string | null,
	series_index: string | null,
	tags: string[],
	metadata_origins?: Partial<{ [key in MetadataField]: MetadataOrigin }>,
	pages: number | null,
	pages_estimated: boolean,
	original_name: string,
	file_size: number,
	format: StoredFormat,
	kind: BookKind,
	direction: PageDirection,
	has_cover: boolean,
	custom_cover: boolean,
	cover_upscaled: boolean,
	repaired?: boolean,
	added_at: Timestamp,
	modified_at: Timestamp,
};

/** A book in calibre's library, which isn't its id in this one. */
export type CalibreId = number & Brand<"CalibreId">;

export type CalibreImport = { kind: "added"; book_id: BookId } |
/** Already in this library; left as it is. */
{ kind: "matched"; book_id: BookId } | { kind: "skipped"; reason: string };

export type CalibreImportOutcome = {
	calibre_id: CalibreId,
	title: string,
	result: Result<CalibreImport, string>,
};

/** What importing the library would do, without changing anything. */
export type CalibrePreview = {
	total: number,
	/** Books with an EPUB (or KEPUB) not yet in this library. */
	new: number,
	/** Books already imported or already in this library. */
	already: number,
	/** Books without an EPUB or KEPUB, by their formats ("PDF", "AZW3, MOBI"). */
	no_epub: ([string, number])[],
};

/** What a connected device supports natively. */
export type Capabilities = {
	/** Collections the user sees on the device itself. */
	native_collections: boolean,
	/** Series name and number shown on the device. */
	series: boolean,
	/** Read status, percentage and last-read date. */
	reading_progress: boolean,
	/** Accumulated reading time per book. */
	reading_time: boolean,
};

/** An online catalogue of comics. */
export type Catalog = "mangainfo" | "metron";

export type CatalogBook = {
	pending_import: boolean,
} & DeviceBookFields;

export type CatalogRecord = {
	catalog: Catalog,
	url: string,
	issue_id: number | null,
};

export type CatalogRecordInput = {
	catalog: Catalog,
	url: string,
	issue_id?: number | null,
};

export type Chapter = {
	/** Zero-based page in reading order. */
	page: number,
	title: string,
};

export type CheckKind = "unreadable" | "drm" | "missing_files" | "broken_links" | "no_cover" | "small_cover" | "no_author" | "series_without_number" | "series_gap" | "unmanifested" |
/** Left out of copies sent to devices automatically. */
"clutter" |
/** Not a problem; some readers want to know. */
"embedded_fonts" |
/** Comic pages that aren't readable images. */
"damaged_pages";

export type Collection = {
	name: string,
	book_count: number,
};

export type CollectionChange = { kind: "create"; name: string } | { kind: "rename"; from: string; to: string } | { kind: "delete"; name: string } | { kind: "add"; name: string; content_ids: ContentId[] } | { kind: "remove"; name: string; content_ids: ContentId[] };

/** A Kobo collection to rename, or merge into the standard one. */
export type CollectionTidy = {
	from: string,
	to: string,
	books: number,
	/**
	 * A collection with the standard name already exists: move the books
	 * into it and delete this one.
	 */
	merge: boolean,
};

export type ComicBook = {
	direction: PageDirection,
	cover: number,
	pages: ComicPage[],
	chapters: Chapter[],
};

export type ComicDetails = {
	contributors: Contributor[],
	description: string | null,
	publisher: string | null,
};

export type ComicDetailsInput = {
	contributors: Contributor[],
	description?: string | null,
	publisher?: string | null,
};

export type ComicPage = {
	width: number,
	height: number,
};

/** What a device calls a book: a Kobo's `ContentID`, or a Kindle file's path. */
export type ContentId = string & Brand<"ContentId">;

/**
 * Someone other than an author, with their MARC relator role ("trl"
 * translator, "ill" illustrator, "edt" editor, "nrt" narrator…), as the ePub
 * Extended Metadata calibre plugin (un-pogaz) reads and writes them.
 */
export type Contributor = {
	name: string,
	role: Recorded<MarcRole>,
};

export type CoverCandidate = {
	source: string,
	/** Largest image the provider offers. */
	url: string,
	/** A smaller image for the picker grid. */
	preview_url: string,
};

export type CoverInfo = {
	width: number,
	height: number,
	quality: CoverQuality,
};

/** How well a cover will fill an e-reader's screen. */
export type CoverQuality =
/** Visibly soft or pixellated. */
"low" |
/** Slightly soft on the sharpest screens. */
"decent" |
/** At least as tall as the tallest current Kobo screen. */
"excellent";

export type DecadeCount = {
	/** The decade's first year; `None` for anything before 1900. */
	decade: number | null,
	read: number,
	to_read: number,
};

/**
 * Where to reach a connected device: its mount point, or `mtp:` and
 * its serial number.
 */
export type DeviceAddress = string & Brand<"DeviceAddress">;

/** A book on a device, with its cover cached on this computer. */
export type DeviceBook = {
	cover: string | null,
} & CatalogBook;

export type DeviceBookFields = {
	/** Stable device-side identifier (Kobo: `ContentID`). */
	id: ContentId,
	title: string,
	author: string | null,
	/**
	 * Path relative to the mount point for sideloaded books; `None` for
	 * store books whose files the user can't manage directly.
	 */
	path: DevicePath | null,
	sideloaded: boolean,
	series: string | null,
	series_number: string | null,
	read_status: ReadStatus,
	/** 0–100. */
	percent_read: number,
	last_read: string | null,
	reading_time_secs: number | null,
	/** When the book arrived on the device. */
	added: string | null,
	file_size: number | null,
	collections: string[],
};

export type DeviceDuplicateGroup = {
	key: string,
	reasons: DuplicateReason[],
	members: DeviceMember[],
};

/** What Parallax's `/.parallax/` records say about a Kobo. */
export type DeviceHistory = {
	/** ContentIDs of Parallax-written books changed by something else since. */
	changed: ContentId[],
	/** ContentIDs of Parallax-written books no longer on the device. */
	missing: ContentId[],
} & DeviceState;

export type DeviceImport =
/** Added as a new library book. */
{ kind: "added"; book_id: BookId } |
/** The library already had this book; the device copy is now linked. */
{ kind: "linked"; book_id: BookId } | { kind: "skipped"; reason: string };

export type DeviceImportOutcome = {
	content_id: ContentId,
	title: string,
	result: Result<DeviceImport, string>,
};

export type DeviceInfo = {
	kind: DeviceKind,
	/** Human-readable model, e.g. "Kobo Libra 2". */
	model: string,
	firmware: string,
	serial: DeviceSerial,
	mount: DeviceAddress,
	transport: Transport,
	capabilities: Capabilities,
	/** The screen comics are prepared for, in portrait pixels. */
	screen: Screen,
	/**
	 * Why the app won't change this device (an untested model, firmware or
	 * database); `None` when it will. Reading still works.
	 */
	read_only: string | null,
	/**
	 * Why the app can't open the device at all (another app holds an MTP
	 * Kindle); `None` when it can.
	 */
	unavailable: string | null,
	/**
	 * A device of this model has been through the hardware checks. An
	 * untested one can still be changed when `read_only` is `None`: that
	 * verdict comes from its database, not its model.
	 */
	tested: boolean,
};

/** Which make of e-reader something is, or came from. */
export type DeviceKind = "kobo" | "kindle";

export type DeviceMember = {
	content_id: ContentId,
	/** "KEPUB", "EPUB", "PDF"… or "Kobo store". */
	format: string,
	size: number | null,
	/** Parallax can remove it (sideloaded). */
	removable: boolean,
	/** Suggested for removal. */
	remove: boolean,
};

/**
 * A change Parallax makes to a Kobo. Logs on Kobos hold these names, so they never
 * change.
 */
export type DeviceOp = "send" | "replace" | "update_details" | "remove" | "collection" | "series" | "tidy" | "restore" | "reading status" | "reading layout" | "restore positions" | "move positions" | "clean images";

/** A file on a device, relative to its storage and with `/` between folders. */
export type DevicePath = string & Brand<"DevicePath">;

/** A device annotation whose range was verified against the reader's EPUB. */
export type DeviceReaderHighlight = {
	cfi: string,
	href: string,
	fraction: number,
	text: string,
	note: string | null,
};

export type DeviceRecord = {
	format: number,
	device_id: string,
	serial: DeviceSerial,
	first_write: Stamp,
	last_write: Stamp,
};

/**
 * An e-reader's serial number, or what stands in for one on a Kindle
 * drive that doesn't say.
 */
export type DeviceSerial = string & Brand<"DeviceSerial">;

/**
 * What `/.parallax/` says, for display. Problems reading it are listed rather
 * than returned as errors.
 */
export type DeviceState = {
	device: DeviceRecord | null,
	books: ManagedBook[],
	/** Newest first. */
	log: LogEntry[],
	problems: string[],
};

/** Dictionary entry for one resolved headword (lemma). */
export type DictionaryEntry = {
	lemma: string,
	displayLemma: string,
	groups: DictionaryPosGroup[],
};

/** Result returned for a lookup query. */
export type DictionaryLookup = {
	/** Original query string passed by the caller. */
	query: string,
	/** Normalized term that was matched. */
	matched: string,
	/**
	 * Matched entries, exact lemma first, followed by inflected base forms
	 * when irregular or contributing additional parts of speech.
	 */
	entries: DictionaryEntry[],
};

/** Senses grouped under one part of speech. */
export type DictionaryPosGroup = {
	partOfSpeech: PartOfSpeech,
	senses: DictionarySense[],
};

/** One meaning of a word. */
export type DictionarySense = {
	definition: string,
	examples: string[],
	synonyms: string[],
};

/** Collections that exist more than once under the same name. */
export type DuplicateCollection = {
	name: string,
	copies: number,
};

export type DuplicateReason = "same_file" | "same_isbn" | "same_title_and_author";

export type EmailSettings = {
	/** The Kindle's address, e.g. `name_abc@kindle.com`. */
	to: string,
	host: string,
	port: number | null,
	user: string,
	/** The approved sender; the SMTP user when empty. */
	from: string,
	/** Implicit TLS (usually port 465) instead of STARTTLS (587). */
	tls: boolean,
};

export type EmailSettingsInput = {
	/** The Kindle's address, e.g. `name_abc@kindle.com`. */
	to: string,
	host: string,
	port?: number | null,
	user: string,
	/** The approved sender; the SMTP user when empty. */
	from: string,
	/** Implicit TLS (usually port 465) instead of STARTTLS (587). */
	tls: boolean,
};

export type EmailSettingsUpdate = {
	/** A new password; `None` keeps the saved one, empty removes it. */
	password?: string | null,
} & EmailSettingsInput;

/** Email settings for the Settings window, with whether a password is saved. */
export type EmailSettingsView = {
	password_saved: boolean,
} & EmailSettings;

/** A file inside a book. */
export type Entry = {
	name: string,
	size: number,
};

/** How the Export Library dialog asks for books to be exported. */
export type ExportRequest = {
	/** `true` for one ZIP archive, `false` for a folder. */
	archive: boolean,
	template: string,
	format: BookFormat,
	/** Put your settings in the archive's manifest. */
	settings?: boolean,
};

export type Exported = {
	book_id: BookId,
	title: string,
	/** Where it went: a file path, or its name inside the archive. */
	result: Result<string, string>,
};

/** The SHA-256 of a whole book file, in lowercase hex. */
export type FileHash = string & Brand<"FileHash">;

export type Finding = {
	check: CheckKind,
	book_ids: BookId[],
	detail: string,
	/** For broken links: what repairing the book would do. */
	repairs?: RepairCounts,
};

/** Newer software than a Kobo has. */
export type FirmwareUpdate = {
	current: string,
	available: string,
	release_notes: string | null,
	/**
	 * Newer than any version Parallax changes, so it would stop making
	 * changes to this Kobo after the update.
	 */
	beyond_support: boolean,
};

export type Flow = "paginated" | "scrolled";

export type Folder = "library" | "backups" | "data";

/**
 * Books grouped by the folder they sit in on the device
 * (`KEpub/<Folder>/…`, or `<Folder>/…` outside `KEpub`). A folder that is a
 * genre is named by the genre's standard name ("Sci-Fi" → "Science
 * Fiction"), so variant folders share one collection.
 */
export type FolderGroup = {
	folder: string,
	content_ids: ContentId[],
};

/** What a folder export did, by file name. */
export type FolderReport = {
	created: string[],
	updated: string[],
	/** Already up to date, or edited by you with nothing new to add. */
	unchanged: string[],
	kept: Kept[],
};

/** Saved as JSON in the library, so a field added later needs a default. */
export type GoodreadsBook = {
	goodreads_id: string,
	/** The title without its trailing "(Series, #N)". */
	title: string,
	series: GoodreadsSeries | null,
	/** The main author first, then the additional authors (translators, editors). */
	authors: string[],
	isbn: string | null,
	isbn13: string | null,
	publisher: string | null,
	binding: string | null,
	pages: number | null,
	year_published: number | null,
	original_year: number | null,
	/** 1 to 5; `None` when you haven't rated it. */
	rating: number | null,
	/**
	 * Goodreads readers' average, 1 to 5. Older exports have it; Goodreads
	 * dropped the column by 2026.
	 */
	average_rating?: number,
	shelf: GoodreadsShelf,
	/** Every shelf it's on, the exclusive one and your own. */
	shelves: GoodreadsShelfEntry[],
	date_read: string | null,
	/**
	 * The date read was filled in with the day you marked it read here,
	 * rather than chosen, so an export's real date replaces it.
	 */
	date_read_guessed?: boolean,
	date_added: string | null,
	read_count: number,
	review: string | null,
};

export type GoodreadsChange = {
	field: GoodreadsField,
	label: string,
	/** What the book says here now. */
	mine: string,
	/** What the new export says. */
	theirs: string,
};

/** A book you changed here and the export changed too, differently. */
export type GoodreadsConflict = {
	goodreads_id: string,
	title: string,
	authors: string[],
	changes: GoodreadsChange[],
};

export type GoodreadsCount = {
	name: string,
	books: number,
};

/** A change you make here. Anything left out stays as it is. */
export type GoodreadsEdit = {
	shelf?: GoodreadsShelf | null,
	/** 1 to 5; 0 clears it. */
	rating?: number | null,
	date_read?: string | null,
	/** Remove the date read (ignored if `date_read` is set). */
	clear_date_read?: boolean,
	add_shelves?: string[],
	remove_shelves?: string[],
};

/**
 * What an export holds: how many books, on which shelves, and how many are
 * already in the library.
 */
export type GoodreadsExportSummary = {
	books: number,
	read: number,
	to_read: number,
	currently_reading: number,
	/** Your own shelves, biggest first, with whether they're new to you here. */
	shelves: GoodreadsShelfSummary[],
	/** Books in the export that match a book in your library. */
	in_library: number,
};

/** Fields you can change here that an export can also change. */
export type GoodreadsField = "shelf" | "rating" | "date_read" | "read_count" | "shelves" | "review";

/** An export you imported, as recorded when you imported it. */
export type GoodreadsImport = {
	imported_at: string,
	file_name: string | null,
	/** When the export file was last changed: usually when you downloaded it. */
	file_modified: string | null,
	/**
	 * The latest date added or read in the export, the nearest thing to its
	 * own date that Goodreads gives.
	 */
	latest_activity: string | null,
	books: number,
	added: number,
	updated: number,
};

/**
 * What your saved Goodreads shelves say about your reading. Books refer to
 * each other by Goodreads Book Id; `books` has every one.
 */
export type GoodreadsInsights = {
	/** The latest import, if any was recorded. */
	import: GoodreadsImport | null,
	/** How many exports have been imported. */
	imports: number,
	totals: Totals,
	/** Dated reads per year, from the first to this year, with empty years. */
	years: YearCount[],
	/** This year so far against the same point last year. */
	pace: Pace | null,
	ratings: Ratings,
	to_read: Backlog,
	/** How long books waited on your shelves before you read them. */
	wait: Wait | null,
	/** Authors you've read most, most first. */
	authors: AuthorCount[],
	/** Series you've started and have more of to read. */
	series: SeriesProgress[],
	/** When the books were first published, oldest first. */
	decades: DecadeCount[],
	lengths: Lengths,
	/** The editions on your shelves, by kind, most first. */
	formats: GoodreadsCount[],
	/** Your own shelves, biggest first. */
	shelves: GoodreadsCount[],
	/** Books read more than once, most reads first. */
	rereads: string[],
	/** Every saved book, in the order saved. */
	books: InsightBook[],
};

/** What your Goodreads shelves say about a book in the library. */
export type GoodreadsMatch = {
	goodreads_id: string,
	shelf: GoodreadsShelf,
	rating: number | null,
	date_read: string | null,
	/** Your own shelves it's on. */
	shelves: string[],
};

/** A saved book the export no longer has. */
export type GoodreadsMissing = {
	goodreads_id: string,
	title: string,
	authors: string[],
	/** Its status now, in words. */
	status: string,
};

/** What to do with a saved book a newer export no longer has. */
export type GoodreadsMissingPick =
/** Keep it as a book of your own. The recommended choice. */
"keep" | "remove";

/** Who wins when you and the export both changed the same thing. */
export type GoodreadsPick =
/** Keep what you set here. The recommended choice. */
"mine" | "goodreads";

/** What importing an export would do, before anything is saved. */
export type GoodreadsPlan = {
	added: number,
	updated: number,
	unchanged: number,
	/** Rows without a Goodreads Book Id, which can't be matched next time. */
	skipped: number,
	conflicts: GoodreadsConflict[],
	missing: GoodreadsMissing[],
	/** A look at the export itself, to show before importing. */
	summary: GoodreadsExportSummary,
};

/** What importing did. */
export type GoodreadsReport = {
	added: number,
	updated: number,
	unchanged: number,
	skipped: number,
	/** Books the export no longer had, kept as your own. */
	kept: number,
	/** Books the export no longer had, removed. */
	removed: number,
	/** Conflicts settled by keeping your changes. */
	kept_yours: number,
	/** Conflicts settled by taking the export's. */
	took_goodreads: number,
};

/**
 * Your decisions, by Goodreads Book Id. Anything not listed gets the
 * recommended choice, so `Resolutions::default()` is "use the recommended
 * choices for everything" and no import is ever left half-decided.
 */
export type GoodreadsResolutions = {
	conflicts?: { [key in string]: GoodreadsPick },
	missing?: { [key in string]: GoodreadsMissingPick },
};

export type GoodreadsSeries = {
	name: string,
	/** As Goodreads writes it: "1", "0.5", or a range like "1-3". */
	number: string,
};

/** The exclusive shelf every Goodreads book is on. */
export type GoodreadsShelf = "read" | "to_read" | "currently_reading" |
/** Anything else Goodreads may add (it was once "did-not-finish" for some users). */
{ other: string };

/** A place on a shelf, with its 1-based position when the export gave one. */
export type GoodreadsShelfEntry = {
	name: string,
	position: number | null,
};

export type GoodreadsShelfSummary = {
	name: string,
	books: number,
	/** Not on any book you've saved from an earlier export. */
	new: boolean,
};

/**
 * A highlight with its key, which only this window gets: written out, it
 * would give away the device's serial number.
 */
export type Highlight = {
	/** Stable while the highlight is. */
	key: string,
} & HighlightFields;

/** The colour of a highlight made in the in-app reader. */
export type HighlightColor = "yellow" | "green" | "blue" | "pink";

/**
 * A highlight as the reader sends it: typed and bounded, as it comes from
 * the same window as the book.
 */
export type HighlightDraft = {
	cfi: string,
	href: string,
	fraction: number,
	text: string,
	note?: string | null,
	color: HighlightColor,
};

export type HighlightFields = {
	book_id: BookId,
	text: string | null,
	note: string | null,
	chapter: string | null,
	/** Only highlights made in Parallax have a colour. */
	color: HighlightColor | null,
	/** Everywhere it was made, without repeats. */
	sources: HighlightSource[],
	created: Timestamp | null,
	modified: Timestamp | null,
	/** Whether any device still has it. `None` if no device ever did. */
	on_device: boolean | null,
	/**
	 * Where it comes among its book's highlights, counting from 0. It's
	 * reading order when every one of them has a CFI. Otherwise they can't
	 * all be compared, and they're grouped by where they were made (Kobo,
	 * Kindle, then Parallax), each group in its own order.
	 */
	position: number,
	/**
	 * `None` when the passage can't be found in the library's copy, so the
	 * book can only be opened where you left off.
	 */
	place: HighlightPlace | null,
};

/** How to write highlights out. */
export type HighlightFormat =
/** A Markdown file for each book, in a folder. */
"folder" | "markdown" | "json" | "csv";

/**
 * A highlight made in the in-app reader. A book has many, so its own id
 * goes beside this one.
 */
export type HighlightId = number & Brand<"HighlightId">;

/** Where to open the reader; the reader's `ReaderPlace`. */
export type HighlightPlace = {
	href: string,
	cfi: string | null,
	quote: string | null,
	fraction: number | null,
};

/** Where a highlight was made. */
export type HighlightSource = "kobo" | "kindle" | "parallax";

export type HighlightsExported = {
	highlights: number,
	books: number,
	/** Set for a folder export. */
	folder: FolderReport | null,
};

export type Identifier = {
	/** e.g. "isbn", "uuid", "calibre"; lowercased. */
	scheme: string | null,
	value: string,
};

export type ImportOutcome = { kind: "added"; book: StoredBook;
/** Another book with the same ISBN or title and first author. */
possible_duplicate_of: BookId | null } |
/** The exact same file is already in the library. */
{ kind: "already_in_library"; book: StoredBook };

export type ImportProgress = {
	index: number,
	total: number,
	title: string,
};

export type ImportResult = {
	path: string,
	outcome: Result<ImportOutcome, string>,
};

/** What the indexing thread is doing. */
export type IndexActivity = {
	indexing: boolean,
	/** Books done and to do in the current pass. */
	done: number,
	total: number,
	paused: boolean,
	/** Another process, such as the CLI, is indexing. */
	busy: boolean,
	/** Indexing waits for this much room. */
	low_space: SearchLowSpace | null,
	/** Why the last pass stopped short, if it did. */
	error: string | null,
	/** Counts the passes that changed what a search would find. */
	changes: number,
};

export type InsightBook = {
	/** Library books it matches. */
	library: BookId[],
} & GoodreadsBook;

export type Issue =
/** The file is unusable or has parts missing. */
"damaged" | "drm" | "no_genre" | "no_author" | "title_from_file" | "no_cover" | "small_cover";

export type IssueChoice = {
	id: number,
	title: string,
};

/** Which backups each Kobo keeps. */
export type Keep =
/** Recent changes, each day's first, and removals: see the constants. */
"history" |
/** Only how the Kobo was before the newest change. */
"latest";

/** A file left alone, and where this export went instead. */
export type Kept = {
	file: string,
	written_as: string,
};

export type KoReaderBook = {
	id: KoReaderBookId,
	title: string,
	authors: string | null,
	time_secs: number,
	last_open: string | null,
	/** Set only when the hash matches one linked library book on this Kobo. */
	library_book_id: BookId | null,
};

/** A book in KOReader's own statistics, which isn't its id in the library. */
export type KoReaderBookId = number & Brand<"KoReaderBookId">;

export type KoReaderStats = { status: "available"; total_secs: number; books: KoReaderBook[] } | { status: "unavailable" };

/** What "Check this Kobo" found. Only reads the device. */
export type KoboHealth = {
	/** Entries whose file is gone: they show as books that won't open. */
	missing_files: Mismatch[],
	/**
	 * Files not in the database: sent since the last eject, or files Nickel
	 * couldn't import.
	 */
	not_imported: Mismatch[],
	duplicate_collections: DuplicateCollection[],
	/** Cached covers of books no longer on the Kobo. */
	orphaned_images: number,
	orphaned_image_bytes: number,
};

export type LengthBucket = {
	min: number,
	/** Exclusive; `None` for the last. */
	max: number | null,
	read: number,
	to_read: number,
};

export type Lengths = {
	buckets: LengthBucket[],
	/** Over read books with a page count. */
	average: number | null,
	longest: string | null,
	shortest: string | null,
};

/** A library book plus the absolute path of its cover thumbnail. */
export type LibraryBook = {
	cover: string | null,
	/** Progress last seen on a device. */
	reading: Reading | null,
	/** Highlights and notes, from devices and Parallax. */
	annotations: number,
} & StoredBook;

export type LibraryDuplicateGroup = {
	key: string,
	reasons: DuplicateReason[],
	members: LibraryMember[],
};

export type LibraryMember = {
	book_id: BookId,
	/** Suggested for removal. */
	remove: boolean,
};

/**
 * A summary row as sent by `library_list`: lightweight book fields plus its
 * cover thumbnail, latest reading state and note count.
 */
export type ListedBookSummary = {
	cover: string | null,
	reading?: Reading,
	annotations?: number,
} & BookSummary;

export type LogEntry = {
	at: string,
	parallax_version: string,
	/** What was done. Another version may log something this one doesn't know. */
	op: Recorded<DeviceOp>,
	content_ids?: ContentId[],
	detail?: string,
	/** File name of the database backup taken before the change. */
	backup?: string,
	/** `None` when it worked, else what went wrong. */
	error?: string,
};

export type ManagedBook = {
	content_id: ContentId,
	/** Relative to the mount point. */
	path: DevicePath,
	/** The desktop library's id for the book, when it came from the library. */
	library_book?: BookId,
	sha256: FileHash,
	size: number,
	first_written: string,
	last_written: string,
	parallax_version: string,
	writes: number,
};

/**
 * The MARC relator codes Parallax names, for what a contributor did.
 * Books carry others, which are kept as they are.
 */
export type MarcRole = "trl" | "ill" | "edt" | "art" | "clr" | "nrt" | "aui" | "aft" | "cov" | "pht" | "ann" | "ctb";

export type Measure = "narrow" | "medium" | "wide";

/** What a window says about one of its commands. */
export type MenuItemState = {
	enabled: boolean,
	checked?: boolean | null,
};

/**
 * The editable subset of [`Metadata`]. Writing replaces all of these fields,
 * except `contributors`, which is left as it is when `None`.
 */
export type MetadataEdit = {
	title: string,
	authors: string[],
	/** `None` leaves the book's contributors as they are. */
	contributors?: Contributor[] | null,
	series?: string | null,
	series_index?: string | null,
	tags: string[],
};

export type MetadataField = "authors" | "contributors" | "series" | "series_index" | "tags" | "publisher" | "description";

export type MetadataOrigin = { kind: "manual" } | { kind: "lookup"; sources: Recorded<MetadataSource>[] };

/**
 * Where something known about a book came from. The text is what's
 * shown, and what's saved in the library, so it never changes.
 */
export type MetadataSource = "Wikidata" | "Open Library" | "Google Books" | "Apple Books" | "Mangainfo" | "Metron" |
/** The series a connected Kobo shows. */
"Kobo" |
/** The folder a book sits in on a Kobo. */
"Kobo folder" | "File name" | "Same series in your library";

/** A database entry whose file is gone, or a file the database doesn't list. */
export type Mismatch = {
	/** Relative to the mount point. */
	path: DevicePath,
	content_id: ContentId,
	/** From the database, for entries; the file name for files. */
	title: string,
};

/** A library book whose copy is on the connected device. */
export type OnDevice = {
	book_id: BookId,
	device_path: DevicePath,
	content_id: ContentId,
	sent_at: Timestamp,
	/** The book was edited (metadata or cover) after it was sent. */
	stale: boolean,
	/**
	 * A comic on the Kobo as its original CBZ (added from the Kobo), not
	 * a copy Parallax prepared. Updating it changes only its details.
	 */
	original_comic: boolean,
};

export type Pace = {
	year: number,
	this_year: number,
	/** Read by today's date last year. */
	last_year_by_now: number,
	last_year: number,
};

/** Which way pages turn. */
export type PageDirection = "ltr" | "rtl";

/** Part of speech for a WordNet sense group. */
export type PartOfSpeech = "noun" | "verb" | "adjective" | "adverb";

export type Passage = {
	/** The document it's in, as a reader addresses it. */
	href: string,
	chapter: string | null,
	snippet: SnippetPart[],
	/** The snippet's text exactly as the book has it, to find it on the page. */
	quote: string,
	/** How far through the book, about. */
	fraction: number,
};

/** What [`sync_reader_places`] moved, by direction. */
export type PlacesSynced = {
	/** Books whose desktop reader place now follows the Kobo. */
	to_reader: number,
	/** Books whose Kobo place now follows the desktop reader. */
	to_kobo: number,
};

export type PlannedCollection = {
	name: string,
	/** The collection doesn't exist on the device yet. */
	new: boolean,
	content_ids: ContentId[],
	/** Titles of the books being added, for the preview. */
	titles: string[],
};

export type Progress = { stage: "preparing"; index: number; total: number; file: string } | { stage: "converting"; index: number; total: number; file: string } | { stage: "processing_comic"; index: number; total: number; file: string; page: number; pages: number } | { stage: "copying"; index: number; total: number; file: string; bytes: number; total_bytes: number } | { stage: "done"; index: number; total: number; file: string; device_path: DevicePath } | { stage: "failed"; index: number; total: number; file: string; error: string };

export type Proposal = {
	book_id: BookId,
	authors?: ProposedAuthors,
	series: ProposedSeries | null,
	genres: ProposedGenre[],
	details?: ProposedDetails,
	record?: CatalogRecord,
	issues?: IssueChoice[],
	/** Sources that couldn't be asked. */
	problems: string[],
};

/** Who wrote a book that doesn't say. */
export type ProposedAuthors = {
	names: string[],
	/** Where they came from: "Apple Books", "Same series in your library"… */
	sources: MetadataSource[],
	confident: boolean,
};

export type ProposedDetails = {
	confident: boolean,
	/**
	 * Where a book's description came from: "Apple Books"… Comics name
	 * their catalog record instead.
	 */
	source?: MetadataSource,
} & ComicDetails;

export type ProposedGenre = {
	name: string,
	sources: MetadataSource[],
	confident: boolean,
};

export type ProposedSeries = {
	name: string,
	index: string | null,
	/** Where it came from: "Kobo", "Wikidata"… */
	source: MetadataSource,
	/** Selected by default. */
	confident: boolean,
};

export type RatingGap = {
	/** Books you rated that have a Goodreads average. */
	books: number,
	mine: number,
	goodreads: number,
};

export type Ratings = {
	/** Read books with each rating, one star first. */
	stars: [number, number, number, number, number],
	/** Read books you didn't rate. */
	unrated: number,
	average: number | null,
	/** Against Goodreads readers, when the export had their averages. */
	against_goodreads: RatingGap | null,
};

/** How far you are in a book, as a device shows it. */
export type ReadStatus = "unread" | "reading" | "finished";

export type ReaderBook = {
	title: string,
	entries: Entry[],
	sections?: SectionExtent[],
	comic?: ComicBook,
	position: ReaderPosition | null,
	/** Where this window was asked to open, ahead of `position`. */
	place?: ReaderPlace,
	settings: ReaderSettings,
	app_theme: AppTheme,
};

/** A highlight, with an optional note, made in the in-app reader. */
export type ReaderHighlight = {
	id: HighlightId,
	cfi: string,
	/** The section, as a path inside the EPUB. */
	href: string,
	/** How far through the book, from 0 to 1, for reading order. */
	fraction: number,
	/** The highlighted text. */
	text: string,
	note: string | null,
	color: HighlightColor,
	created_at: Timestamp,
	updated_at: Timestamp,
};

/**
 * Where in a book to open it. The reader takes the first that works: the
 * CFI, then the quote within `href`, then the fraction of the whole book,
 * then the start of `href`. In a comic, `href` is a `comic-page/N`.
 */
export type ReaderPlace = {
	href: string,
	cfi?: string,
	quote?: string,
	fraction?: number,
};

/**
 * Where in a book to open it. The reader takes the first that works: the
 * CFI, then the quote within `href`, then the fraction of the whole book,
 * then the start of `href`. In a comic, `href` is a `comic-page/N`.
 */
export type ReaderPlaceInput = {
	href: string,
	cfi?: string | null,
	quote?: string | null,
	fraction?: number | null,
};

/**
 * Where the in-app reader was last in a book.
 *
 * `cfi` is exact but only holds for this copy of the book; `href`, `fraction`
 * and `quote` find the place again if it stops resolving.
 */
export type ReaderPosition = {
	/** An EPUB section path, or a comic's zero-based `comic-page/<index>`. */
	href: string,
	cfi: string,
	/** How far through the book, from 0 to 1. */
	fraction: number,
	/** The start of the text on the page. */
	quote: string | null,
};

/**
 * Where the in-app reader was last in a book.
 *
 * `cfi` is exact but only holds for this copy of the book; `href`, `fraction`
 * and `quote` find the place again if it stops resolving.
 */
export type ReaderPositionInput = {
	/** An EPUB section path, or a comic's zero-based `comic-page/<index>`. */
	href: string,
	cfi: string,
	/** How far through the book, from 0 to 1. */
	fraction: number,
	/** The start of the text on the page. */
	quote?: string | null,
};

/**
 * Each field falls back to its default, so settings saved by an older build
 * still load. Unknown values are refused.
 */
export type ReaderSettings = {
	/** Percent of the book's own text size. */
	fontSize: number,
	theme: Theme,
	flow: Flow,
	/** How long a line may get. */
	width: Measure,
	margins: Measure,
	spread: Spread,
	spacing: Spacing,
	/** Read-aloud speed, as a percent of normal. */
	speechRate: number,
	/** The system voice to read aloud with, by its URI; `None` for the default. */
	voice: string | null,
};

/**
 * Each field falls back to its default, so settings saved by an older build
 * still load. Unknown values are refused.
 */
export type ReaderSettingsInput = {
	/** Percent of the book's own text size. */
	fontSize?: number,
	theme?: Theme,
	flow?: Flow,
	/** How long a line may get. */
	width?: Measure,
	margins?: Measure,
	spread?: Spread,
	spacing?: Spacing,
	/** Read-aloud speed, as a percent of normal. */
	speechRate?: number,
	/** The system voice to read aloud with, by its URI; `None` for the default. */
	voice?: string | null,
};

/** Reading progress as a device last reported it. */
export type Reading = {
	device_serial: DeviceSerial,
	status: ReadStatus,
	percent: number,
	last_read: Timestamp | null,
	time_spent_secs: number | null,
	/** When the app read it from the device. */
	seen_at: Timestamp,
};

export type ReadingStats = {
	device_model: string,
	/** Reading time over the books on the device. */
	total_secs: number,
	books_on_device: number,
	/** In progress, most recently read first. */
	reading: StatBook[],
	/** Every finished book, most recently finished first. */
	finished: StatBook[],
	/** The ten books with the most reading time. */
	most_time: StatBook[],
	/** KOReader history stays separate from the Kobo’s own reading history. */
	koreader?: KoReaderStats,
};

/** What [`reconcile`] did. A step turned off in Settings counts nothing. */
export type Reconciled = {
	/** Books whose series was applied. */
	series: number,
	/** Books added to collections by grouping rules. */
	grouped: number,
	/** Books sent again whose place was put back. */
	positions: number,
	/** Books given the reading layout from Settings. */
	layout: number,
	/** Books whose place moved between the Kobo and the desktop reader. */
	places: PlacesSynced,
	/** Library books whose reading progress changed. */
	reading: number,
	/** Highlights, notes and bookmarks new, changed or removed on the device. */
	annotations: number,
};

/**
 * Something read from a file that another version of Parallax, or something
 * else, may have written: a `T`, or the text of one this version doesn't
 * know, which is kept as it is.
 *
 * Reading it also takes serde's map form of a known unit variant, such as
 * `{"trl": null}`, which Parallax never writes.
 */
export type Recorded<T> = T | string;

export type RemoveOutcome = {
	content_id: ContentId,
	book_id: BookId | null,
	result: Result<null, string>,
};

/** How many broken links and pictures can be put right, and how. */
export type RepairCounts = {
	/** Cover pages that will show the book's cover again. */
	covers: number,
	/** Links and pictures pointed at the right file. */
	paths: number,
	/** Links to files the book doesn't have, kept as plain text. */
	unlinked: number,
	/** Pictures that aren't in the book, which nothing can bring back. */
	remaining: number,
};

export type RestoreOutcome = {
	/** The backup of how the Kobo was just before going back. */
	safety_backup: string,
	/** Book files put back on the Kobo. */
	files_restored: number,
};

/** What's worth raising about books just added. */
export type Review = {
	findings: ReviewFinding[],
	/** Probable duplicates involving these books. */
	duplicates: LibraryDuplicateGroup[],
	/** Too many books to review without being asked. */
	bulk: boolean,
};

export type ReviewFinding = {
	issue: Issue,
	book_id: BookId,
	detail: string,
};

export type Rule = {
	id: RuleId,
	kind: RuleKind,
	enabled: boolean,
	/** Only make a collection once at least this many books share the value. */
	min_books: number,
	/** Prepended to collection names, e.g. "Series: ". */
	prefix: string,
};

/** What a rule does, to add one or change one. */
export type RuleDraft = {
	kind: RuleKind,
	enabled: boolean,
	/** See [`Rule::min_books`]. At least 1. */
	min_books: number,
	prefix: string,
};

/** A grouping rule. */
export type RuleId = number & Brand<"RuleId">;

export type RuleKind =
/** One collection per series. */
"series" |
/** One collection per tag. */
"tag" |
/** One collection per author. */
"author" |
/**
 * One collection per genre (tags that are genres, under their standard
 * names, or the genre folder a book sits in on the Kobo).
 */
"genre";

export type SavedStats = {
	device_serial: DeviceSerial,
	taken_at: Timestamp,
	/** As saved, so stats from an older version lack what was added since. */
	stats: ReadingStats,
};

/** The screen pages are prepared for, in portrait pixels. */
export type Screen = {
	width: number,
	height: number,
	/** A colour panel (Kaleido) rather than black and white. */
	colour: boolean,
	source: ScreenSource,
};

/** Where a device's screen size came from. */
export type ScreenSource =
/** A known model's published screen size. */
"model" |
/** Measured from the device's own full-screen cover images. */
"covers" |
/** Nothing better was available, so a common size was assumed. */
"assumed";

/** Whether searching inside books is on, and what it takes. */
export type SearchInfo = {
	enabled: boolean,
	/** Books it would cover. */
	books: number,
	/** Roughly the room their index needs. */
	estimate_bytes: number,
	/** The room the index takes now. */
	index_bytes: number,
};

/** Free space that's short of what indexing needs. */
export type SearchLowSpace = {
	free: number,
	needed: number,
};

export type SearchOptions = {
	/** Only this book, paging through its passages rather than through books. */
	book?: BookId | null,
	offset?: number,
	/** Books on a page. */
	limit?: number,
	/** Passages shown for each book. */
	passages?: number,
};

export type SearchResults = {
	/** A page of books, best first. */
	books: BookHit[],
	total_books: number,
	total_matches: number,
	/** Nothing had every word, so these have some of them. */
	relaxed: boolean,
	status: Status,
};

/** Reading extent of one spine document, in reading order. */
export type SectionExtent = {
	/** Zip entry path relative to the archive root, matching foliate's section id. */
	href: string,
	/** Words in the document's body (with CJK character pairs). */
	words: number,
	/** True when the section is an image-led or fixed-layout page. */
	is_image_page: boolean,
	/** False when the spine itemref sets `linear="no"` (such as endnotes). */
	linear: boolean,
};

/** `E` is a [`SendError`] for a device; emailing a book fails in its own ways. */
export type SendOutcome = {
	/** What was sent: a file path, or a library book's title. */
	source: string,
	book_id: BookId | null,
	result: Result<SentInfo, string>,
};

/** What sending books did. */
export type Sent = {
	outcomes: SendOutcome[],
	/**
	 * Why the books that were sent couldn't be added to collections. They're
	 * on the device all the same.
	 */
	filing_error: string | null,
};

export type SentInfo = {
	device_path: DevicePath,
	content_id: ContentId,
	bytes: number,
	/** Comic pages left out because they aren't readable images. */
	skipped_pages: string[],
	/**
	 * Only the title, author and series were updated; the file on the
	 * device was left as it was (a comic that is there as its original CBZ).
	 */
	details_only: boolean,
};

export type SeriesProgress = {
	name: string,
	author: string | null,
	/** Numbers read, in order, as Goodreads writes them. */
	read: string[],
	/** Numbers on your other shelves. */
	unread: string[],
	/** Whole numbers before the latest one read that aren't on your shelves. */
	missing: number[],
};

/** A setting's new value. */
export type SettingChange = {
	key: SettingKey,
	value: string | null,
};

/** A point the library can go back to, newest first in [`snapshots`]. */
export type Snapshot = {
	file: string,
	at: Timestamp,
	/** The change this was taken before, which another version may have made. */
	op: Recorded<SnapshotOp>,
	/** What it changed, in words: a title, or "3 books". */
	detail: string | null,
	/** Books in the library at the time. */
	books: number,
	/** Why this snapshot can't be used; `None` when it can. */
	blocked?: string,
};

/**
 * A change a snapshot is taken before. Snapshots hold these names, so they never
 * change.
 */
export type SnapshotOp = "remove" | "restore" | "kindle-import" | "tidy" | "calibre" | "kobo-import" | "repair" | "tune_up" | "enhance";

export type SnapshotRestore = {
	/** The snapshot of how the library was just before going back. */
	safety_snapshot: string,
	/** Books brought back from `removed/`. */
	restored: number,
	/** Books added since the snapshot, moved to `removed/`. */
	set_aside: number,
	/** Books in the snapshot whose files are gone for good. */
	lost: string[],
};

/** A run of a snippet; `hit` for the words that matched. */
export type SnippetPart = {
	text: string,
	hit: boolean,
};

export type Spacing =
/** The publisher's line height. */
"book" | "relaxed" | "loose";

export type Spread =
/** Two pages side by side when the window is wide enough. */
"auto" | "single";

export type Stamp = {
	at: string,
	parallax_version: string,
	firmware: string,
	db_version: number | null,
};

/** What tuning up fixed before looking anything up. */
export type Started = {
	repaired: number,
	/** Books whose genres got their standard names. */
	retagged: number,
};

export type StatBook = {
	content_id: ContentId,
	title: string,
	author: string | null,
	percent: number,
	/** Time Nickel counted in this book (only while it's on the device). */
	time_secs: number | null,
	/** Nickel's estimate of the time left. */
	left_secs: number | null,
	last_read: string | null,
	/** The latest finish; `None` if never finished. */
	finished_at: string | null,
	times_finished: number,
	/** Still on the Kobo (finished books can have been removed). */
	on_device: boolean,
};

/** How much of the library the index covers. */
export type Status = {
	/** Books with text to index, comics aside. */
	books: number,
	indexed: number,
	/** Books that couldn't be read. */
	failed: number,
	/** Books whose files can't be had just now. */
	unavailable: number,
};

export type StoredBook = {
	id: BookId,
	title: string,
	authors: string[],
	/**
	 * `None` when not read from the EPUB yet; exports then leave the EPUB's
	 * contributors as they are.
	 */
	contributors: Contributor[] | null,
	series: string | null,
	series_index: string | null,
	tags: string[],
	language: string | null,
	publisher: string | null,
	/** ISO 8601, to whatever precision the EPUB gives. */
	published: string | null,
	description: string | null,
	identifiers: Identifier[],
	metadata_origins?: Partial<{ [key in MetadataField]: MetadataOrigin }>,
	/** `None` when the EPUB couldn't be measured. */
	words: number | null,
	pages: number | null,
	/** The pages were worked out from the words, not listed by the publisher. */
	pages_estimated: boolean,
	original_name: string,
	file_size: number,
	/** The stored file: EPUB, or CBZ for comics. */
	format: StoredFormat,
	kind: BookKind,
	/** Which way pages turn; books are always left to right. */
	direction: PageDirection,
	has_cover: boolean,
	/** The cover was chosen by the user rather than taken from the EPUB. */
	custom_cover: boolean,
	/** The custom cover came from the upscaler. */
	cover_upscaled: boolean,
	/**
	 * Broken links and cover pages are put right in the copies that are read,
	 * sent and exported. The stored original stays as it was.
	 */
	repaired: boolean,
	added_at: Timestamp,
	modified_at: Timestamp,
};

/** The stored file's format; comics are always kept as CBZ. */
export type StoredFormat = "epub" | "cbz";

export type StoredHighlight = DeviceReaderHighlight | ReaderHighlight;

/** A tag to rename across the library. */
export type TagChange = {
	from: string,
	to: string,
	book_ids: BookId[],
	/**
	 * The tag is this genre written another way. When false it only
	 * mentions it ("Space Opera"), so it isn't chosen by default.
	 */
	exact: boolean,
};

export type Theme =
/** As the app is. */
"auto" | "light" | "sepia" | "mist" | "pine" | "dusk" | "dark" | "contrast";

/** The changes the user chose: (from, to) pairs from a [`TidyPlan`]. */
export type TidyChoice = {
	tags: ([string, string])[],
	collections: ([string, string])[],
};

export type TidyPlan = {
	tags: TagChange[],
	collections: CollectionTidy[],
};

export type TidyResult = {
	/** Library books whose tags changed. */
	books: number,
	/** Kobo collections renamed or merged. */
	collections: number,
};

/**
 * A time as Parallax saves and shows it, usually RFC 3339. It's the saved
 * text itself, so that loading and saving never rewrites it, whatever its
 * precision or form: a device's, an older version's or one edited by hand.
 *
 * Times compare as their text does, which is the order the database puts
 * them in too. Between the times Parallax writes for itself, all in UTC
 * with `Z`, that is the order they happened in, except that one to the
 * second counts as later than any to the millisecond in that second.
 */
export type Timestamp = string;

export type Totals = {
	books: number,
	read: number,
	to_read: number,
	reading: number,
	/** On another exclusive shelf Goodreads may add. */
	other: number,
	/** Read books with a rating. */
	rated: number,
	reviewed: number,
	/** Pages of the read books that have a page count. */
	pages_read: number,
	/** Read books without a date read. */
	read_undated: number,
	/** Books matching at least one library book. */
	in_library: number,
};

export type TransferEstimate = {
	bytes: number,
	free: number,
	width: number,
	height: number,
	source: ScreenSource,
};

/** How the computer reaches the device's storage. */
export type Transport =
/** Mounted as a drive (USB mass storage). */
"drive" |
/** Media Transfer Protocol, used by recent Kindles. Not a drive. */
"mtp";

/** What the main window shows about an update. */
export type UpdateInfo = {
	version: string,
	current: string,
	/** The release notes, in Markdown. */
	notes: string | null,
	/** Downloaded already, so installing only needs a restart. */
	ready: boolean,
};

export type UpdateProgress = {
	downloaded: number,
	total: number | null,
};

/** An upscaled cover waiting to be kept or discarded. */
export type UpscalePreview = {
	id: BookId,
	run: number,
	before: string,
	after: string,
	before_size: [number, number],
	after_size: [number, number],
};

export type UpscaleProgress = {
	id: BookId,
	/** Whether the slower, detailed model is the one running. */
	detailed: boolean,
	done: number,
	total: number,
};

export type Wait = {
	/** Books added before the day they were read. */
	books: number,
	median_days: number,
	/** The one that waited longest. */
	longest: string,
	longest_days: number,
	/** Read books added on or after the day read: logged once finished. */
	logged_after: number,
};

export type YearCount = {
	year: number,
	books: number,
	pages: number,
};
