// The windows the library opens over itself, but for the ones that go through
// books one by one (BookReviews).
import type { BookId, DeviceInfo, ExportRequest } from "../api/bindings";
import { CalibreImport } from "../components/CalibreImport";
import { ExportLibrary } from "../components/ExportLibrary";
import { GoodreadsImport } from "../components/GoodreadsImport";
import { LibraryCheck } from "../components/LibraryCheck";
import { NameDialog } from "../components/NameDialog";
import { RevertChanges } from "../components/RevertChanges";
import { SearchInside } from "../components/SearchInside";
import { TidyGenres } from "../components/TidyGenres";
import { TuneUp } from "../components/TuneUp";
import { isKindle } from "../device";
import { goodreadsSummary } from "../goodreads";
import type { Notify } from "./notice";
import type { DeviceContents } from "./useDeviceContents";
import type { DialogState } from "./useDialogs";
import type { Library } from "./useLibrary";
import type { ReviewQueue } from "./useReviewQueue";
import type { Transfers } from "./useTransferProgress";

interface Props {
  dialogs: DialogState;
  library: Library;
  device: DeviceInfo | null;
  contents: DeviceContents;
  transfers: Transfers;
  /** How many selected books a new collection would start with. */
  collecting: number;
  onNewCollection: (name: string) => Promise<void>;
  onExport: (ids: BookId[], request: ExportRequest) => void;
  /** Books were added, to be looked over. */
  onAdded: ReviewQueue["add"];
  onShowBook: (id: BookId) => void;
  onReverted: () => void;
  /** Books were fixed: everything showing them should catch up. */
  onFixed: () => void;
  /** Any open edit form should load again. */
  onEnhanced: () => void;
  notify: Notify;
}

export function LibraryDialogs({
  dialogs,
  library,
  device,
  contents,
  transfers,
  collecting,
  onNewCollection,
  onExport,
  onAdded,
  onShowBook,
  onReverted,
  onFixed,
  onEnhanced,
  notify,
}: Props) {
  const { open, show, close } = dialogs;
  const { exporting } = open;
  const { books, refresh, refreshGoodreads } = library;
  const { refreshCopies, refreshCollections, touch } = contents;
  return (
    <>
      {open.searchInside !== undefined && (
        <SearchInside
          initial={open.searchInside}
          books={books}
          onClose={() => close("searchInside")}
        />
      )}
      {open.newCollection && (
        <NameDialog
          title={`New collection with ${collecting} ${collecting === 1 ? "book" : "books"}`}
          confirmLabel="Create"
          onClose={() => close("newCollection")}
          onSubmit={onNewCollection}
        />
      )}
      {open.tidyingGenres && (
        <TidyGenres
          mount={
            device && device.read_only === null && !isKindle(device)
              ? device.mount
              : null
          }
          onDone={() => {
            refresh();
            if (device && !isKindle(device)) {
              touch();
              void refreshCollections(device);
            }
          }}
          onClose={() => close("tidyingGenres")}
        />
      )}
      {exporting && (
        <ExportLibrary
          count={exporting.ids.length}
          selection={exporting.selection}
          onExport={(request) => {
            close("exporting");
            onExport(exporting.ids, request);
          }}
          onClose={() => close("exporting")}
        />
      )}
      {open.calibre && (
        <CalibreImport
          onImported={(ids) => {
            void refresh().then(() => onAdded(ids, [], "calibre"));
          }}
          onClose={() => close("calibre")}
        />
      )}
      {open.goodreads && (
        <GoodreadsImport
          onClose={() => close("goodreads")}
          onImported={(report) => {
            void refreshGoodreads();
            notify({
              kind: "info",
              text: `${goodreadsSummary(report)} See what they say about your reading in Reading › Goodreads.`,
            });
          }}
        />
      )}
      {open.reverting && (
        <RevertChanges
          device={device}
          start={open.reverting}
          onReverted={(scope, text) => {
            close("reverting");
            onReverted();
            notify({ kind: "info", text });
            if (scope === "library") void refresh();
            if (device) {
              if (scope === "kobo") {
                contents.clearChanges();
                transfers.clear();
              }
              touch();
              refreshCopies(device);
              void refreshCollections(device);
            }
          }}
          onClose={() => close("reverting")}
        />
      )}
      {open.checking && (
        <LibraryCheck
          books={new Map(books.map((b) => [b.id, b]))}
          onShow={(id) => {
            close("checking");
            onShowBook(id);
          }}
          mount={device?.mount ?? null}
          onCovers={(findings) => {
            close("checking");
            const ids = findings.flatMap((f) => f.book_ids);
            show("fixing", {
              purpose: { kind: "covers" },
              batch: {
                ids,
                failed: [],
                review: {
                  findings: findings.flatMap((f) =>
                    f.check === "no_cover" || f.check === "small_cover"
                      ? [
                          {
                            issue: f.check,
                            book_id: f.book_ids[0],
                            detail: f.detail,
                          },
                        ]
                      : [],
                  ),
                  duplicates: [],
                  bulk: true,
                },
              },
            });
          }}
          onChanged={onFixed}
          onClose={() => close("checking")}
        />
      )}
      {open.tuningUp && (
        <TuneUp
          ids={books.map((b) => b.id)}
          mount={device?.mount ?? null}
          onChanged={async () => {
            await refresh();
            onEnhanced();
            void refreshCopies(device);
          }}
          onDone={({ review, ...left }) => {
            close("tuningUp");
            show("fixing", {
              purpose: { kind: "tune-up", ...left },
              batch: {
                ids: books.map((b) => b.id),
                failed: [],
                review: { ...review, bulk: true },
              },
            });
          }}
          onClose={() => close("tuningUp")}
        />
      )}
    </>
  );
}
