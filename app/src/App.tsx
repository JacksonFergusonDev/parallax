// The library window. This puts together what src/shell holds: the state each
// part of it owns (the use… hooks), what can be done with it, and the pieces of
// the window that show it. Work that takes turns is noted in `working` here.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAnnounce } from "./a11y/announce";
import type { BookId, MetadataEdit } from "./api/bindings";
import { coverSrc, upscaleAvailable } from "./api/covers";
import { type Book, updateBook } from "./api/library";
import { prefetchReading } from "./api/reading";
import { libraryDuplicates } from "./api/upkeep";
import { useBookProgress } from "./bookProgress";
import { useBookSelection } from "./bookSelection";
import { DeviceView } from "./components/DeviceView";
import { KoboNotice } from "./components/KoboNotice";
import { ReadingTab } from "./components/ReadingTab";
import { UpdateNotice } from "./components/UpdateNotice";
import { brand, isKindle } from "./device";
import { libraryReviewGroups } from "./duplicates";
import { useKoboNotice } from "./koboNotice";
import { isFiltered, NO_FILTER, type LibraryFilter } from "./libraryFilter";
import { usePresentation } from "./presentation";
import type { View } from "./preferences";
import { useSetup } from "./setup/setup";
import { SetupFlow } from "./setup/SetupFlow";
import { BookReviews } from "./shell/BookReviews";
import { DetailsPanel } from "./shell/DetailsPanel";
import { deviceChanges } from "./shell/deviceChanges";
import { runExport } from "./shell/exportBooks";
import { LibraryBooks } from "./shell/LibraryBooks";
import { LibraryDialogs } from "./shell/LibraryDialogs";
import { LibraryFooter, LibraryStatus } from "./shell/LibraryFooter";
import { LibraryToolsWindow } from "./shell/LibraryToolsWindow";
import { LibraryToolbar } from "./shell/LibraryToolbar";
import { useLibraryMenu, type LibraryActions } from "./shell/useLibraryMenu";
import type { Notice } from "./shell/notice";
import { libraryRemoval } from "./shell/removal";
import { TopBar } from "./shell/TopBar";
import { useConnectedDevice } from "./shell/useConnectedDevice";
import { useDeviceContents } from "./shell/useDeviceContents";
import { useDialogs } from "./shell/useDialogs";
import { useEmailToKindle } from "./shell/useEmailToKindle";
import { useImports } from "./shell/useImports";
import { useLibrary } from "./shell/useLibrary";
import { useLibraryView } from "./shell/useLibraryView";
import { useMainView } from "./shell/useMainView";
import { useReconcile } from "./shell/useReconcile";
import { useReviewQueue } from "./shell/useReviewQueue";
import { useSending } from "./shell/useSending";
import { useShortcuts } from "./shell/useShortcuts";
import { useTransferProgress } from "./shell/useTransferProgress";
import type { Work } from "./shell/work";
import { useUpdate } from "./updates";
import "./styles.css";

const idsOf = (books: Book[]) => books.map((b) => b.id);

export default function App() {
  const appRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const toolsButton = useRef<HTMLButtonElement>(null);
  const [notice, notify] = useState<Notice | null>(null);
  const [working, setWorking] = useState<Work | null>(null);
  const [bookOperation, runBookOperation, runInTurn] = useBookProgress();
  const dialogs = useDialogs();
  const { show, close } = dialogs;

  const library = useLibrary(notify);
  const { books, loaded, refresh, replace } = library;
  const { device, detected, disconnect } = useConnectedDevice();
  const view = useMainView(device !== null);
  const setup = useSetup(loaded, books.length);
  usePresentation(appRef, loaded && detected && view.themed && setup.known);
  // Setup has its own word about an untested Kobo.
  const koboNotice = useKoboNotice(setup.open ? null : device);
  const update = useUpdate();
  const [canUpscale, setCanUpscale] = useState(false);
  useEffect(() => {
    upscaleAvailable()
      .then(setCanUpscale)
      .catch(() => {});
  }, []);
  useEffect(() => {
    if (loaded && detected) prefetchReading();
  }, [loaded, detected]);

  /** "Kobo" or "Kindle", for copy about the connected device. */
  const deviceName = brand(device);
  /** The connected Kobo, if books can be sent to it. */
  const writable =
    device?.read_only === null && !device.unavailable ? device : null;
  const contents = useDeviceContents(device, books);
  const { onDevice, refreshCopies } = contents;
  useReconcile(device, contents, refresh, notify);
  const [aboutOpen, setAboutOpen] = useState(false);

  const listing = useLibraryView(
    books,
    contents.facts,
    deviceName,
    device !== null,
  );
  const { query, visible } = listing;
  const { selected, setSelected, clearAnchor, onSelect, onShiftSelect } =
    useBookSelection(listing.order);
  const deselect = useCallback(() => setSelected(new Set()), [setSelected]);
  const changeFilter = (next: LibraryFilter) => {
    listing.setFilter(next);
    clearAnchor();
    // Remove and Send act on the selection, so it mustn't hold hidden books.
    const shown = new Set(idsOf(listing.matching(next)));
    setSelected((prev) => new Set([...prev].filter((id) => shown.has(id))));
  };
  const selectedBooks = useMemo(
    () => books.filter((b) => selected.has(b.id)),
    [books, selected],
  );
  // Memoised: a transfer's progress renders this often, and goes through every
  // book shown.
  const { toSend, toUpdate, alreadyThere } = useMemo(() => {
    const chosen = visible.filter((b) => selected.has(b.id));
    return {
      toSend: chosen.filter((b) => !onDevice.has(b.id)),
      toUpdate: chosen.filter((b) => onDevice.get(b.id)?.stale),
      alreadyThere: chosen.filter((b) => onDevice.has(b.id)),
    };
  }, [visible, selected, onDevice]);

  const reviews = useReviewQueue(writable, notify);
  const { importing, dragging, chooseFiles, chooseComicFolder } = useImports({
    runInTurn,
    refresh,
    review: reviews.add,
    notice,
    notify,
  });
  const busy = working ?? (importing ? "importing" : null);
  const transfers = useTransferProgress();
  const changes = deviceChanges({
    device,
    disconnect,
    contents,
    transfers,
    setWorking,
    notify,
  });
  const sending = useSending({
    device,
    writable,
    books,
    alreadyThere,
    contents,
    changes,
    transfers,
    working,
    setWorking,
    notify,
  });
  const email = useEmailToKindle({
    selected,
    busy: busy !== null,
    transfers,
    setWorking,
    notify,
  });
  const prepareRemoval = libraryRemoval({
    writable,
    working,
    contents,
    transfers,
    changes,
    onRemoved: deselect,
    refresh,
  });
  const remove = async () => {
    if (!selected.size || busy) return;
    setWorking("removing");
    try {
      const removal = await prepareRemoval([...selected]);
      if (!removal) return;
      notify(null);
      // Dropped files may have started while you were being asked.
      await runInTurn("Removing", removal.run, removal.starting);
    } catch (e) {
      notify({ kind: "error", text: String(e) });
    } finally {
      setWorking(null);
    }
  };

  /** Bumped when an enhance saves, so an open edit form reloads. */
  const [enhanced, setEnhanced] = useState(0);
  const onEnhanced = () => setEnhanced((n) => n + 1);
  /** Books were fixed: reload them, and any open edit form. */
  const onFixed = () => {
    void refresh();
    onEnhanced();
    void refreshCopies(device);
  };
  const save = async (id: BookId, edit: MetadataEdit) => {
    replace([await updateBook(id, edit)]);
    // Not waited for: the device may be busy with a long send.
    void refreshCopies(device);
  };
  const onEdited = (updated: Book) => {
    replace([updated]);
    if (listing.filter.kind && updated.kind !== listing.filter.kind) {
      setSelected((current) => {
        const next = new Set(current);
        next.delete(updated.id);
        return next;
      });
    }
    void refreshCopies(device);
  };

  /** Clears the selection. From the details panel, which goes with it, or with
   * the keyboard nowhere (a Save button that disabled itself drops it), the
   * keyboard goes back to the book. */
  const closeDetails = () => {
    const app = appRef.current;
    const active = document.activeElement;
    const book =
      active === document.body ||
      app?.querySelector(".panel-slot")?.contains(active)
        ? app?.querySelector<HTMLElement>(
            '.tab-panel:not([hidden]) :is(.card, .list-row)[aria-pressed="true"]',
          )
        : null;
    deselect();
    clearAnchor();
    book?.focus();
  };
  const closeTools = useCallback(() => {
    close("tools");
    toolsButton.current?.focus();
  }, [close]);

  /** What the tools act on: the selected books, or all shown without any. */
  const chosen = () => (selected.size ? [...selected] : idsOf(visible));
  const actions: LibraryActions = {
    addFiles: () => void chooseFiles(),
    addComicFolder: () => void chooseComicFolder(),
    focusSearch: () => {
      searchRef.current?.focus();
      searchRef.current?.select();
    },
    searchInside: () => show("searchInside", query),
    exportBooks: () => {
      const ids = chosen();
      if (ids.length > 0)
        show("exporting", { ids, selection: selected.size > 0 });
    },
    enhance: () => show("enhancing", chosen()),
    findDuplicates: () => {
      const byId = new Map(books.map((b) => [b.id, b]));
      show(
        "duplicates",
        libraryDuplicates().then((groups) =>
          libraryReviewGroups(groups, byId, (id) => onDevice.has(id), coverSrc),
        ),
      );
    },
    remove: () => void remove(),
    send: () => void sending.send(idsOf(toSend)),
    update: () => void sending.update(idsOf(toUpdate)),
    eject: () => void changes.eject(),
  };

  // Setup has the window to itself, so its shortcuts would act unseen.
  useShortcuts(!setup.open, {
    focusSearch: actions.focusSearch,
    searchInside: actions.searchInside,
    focusDetails: () =>
      appRef.current
        ?.querySelector<HTMLElement>(".panel-slot :is(input, button, select)")
        ?.focus(),
    addFiles: actions.addFiles,
    show: (next) => {
      deselect();
      view.show(next);
    },
    selectAll: () => setSelected(new Set(idsOf(visible))),
    closeDetails,
  });
  useLibraryMenu({
    actions,
    show,
    view,
    layout: listing.layout,
    setup,
    books: books.length,
    selected: selected.size,
    connected: device !== null,
    canSend: device?.read_only === null && toSend.length > 0,
    canUpdate: device !== null && toUpdate.length > 0,
    busy: busy !== null,
  });

  // Notices, and how many books a search or filter leaves.
  useAnnounce(notice?.text, { urgent: notice?.kind === "error", key: notice });
  useAnnounce(
    view.active === "library" && (query.trim() || isFiltered(listing.filter))
      ? `${visible.length} of ${books.length} books shown`
      : null,
    { delay: 700 },
  );

  const openTab = (next: View) => {
    if (next !== "library") deselect();
    view.show(next);
  };

  return (
    <div ref={appRef} className={`app ${dragging ? "dragging" : ""}`}>
      {/* Setup covers the window; what's behind it keeps its state. */}
      <div className="app-main" inert={setup.open}>
        <TopBar
          active={view.active}
          onView={openTab}
          device={device}
          onAbout={() => setAboutOpen(true)}
          query={query}
          onQuery={listing.setQuery}
          onSearchInside={actions.searchInside}
          searchRef={searchRef}
        />
        {update.update && !setup.open && (
          <UpdateNotice
            update={update.update}
            stage={update.stage}
            busy={busy !== null}
            onInstall={() => void update.install()}
            onSkip={() => void update.skip().catch(console.error)}
            onClose={update.close}
          />
        )}
        {koboNotice.notice && (
          <KoboNotice
            notice={koboNotice.notice}
            standing={koboNotice.standing}
            onClose={koboNotice.close}
            onDismiss={koboNotice.dismiss}
          />
        )}

        {/* Retain loaded data, decoded images and scroll positions across tabs.
          Disconnecting unmounts the device panel, so reconnects read fresh data. */}
        {view.readingOpened && (
          <div
            className="tab-panel"
            role="tabpanel"
            aria-label="Reading"
            hidden={view.active !== "reading"}
          >
            <main className="scroll reading-scroll">
              <ReadingTab
                active={view.active === "reading"}
                source={view.readingSource}
                onSource={view.setReadingSource}
                mount={device && !isKindle(device) ? device.mount : null}
                library={books}
                goodreadsStamp={library.goodreads}
                onGoodreadsImport={() => show("goodreads")}
              />
            </main>
          </div>
        )}
        {device && (
          <div
            className="tab-panel"
            role="tabpanel"
            aria-label={`On ${deviceName}`}
            hidden={view.active !== "device"}
          >
            {device.unavailable ? (
              <div className="body">
                <main className="content">
                  <div className="empty">
                    <p>
                      {device.model} is connected, but Parallax can't open it.
                    </p>
                    <p className="muted">{device.unavailable}</p>
                  </div>
                </main>
              </div>
            ) : (
              <DeviceView
                key={JSON.stringify([device.mount, device.serial])}
                revision={contents.revision}
                device={device}
                query={query}
                libraryByContentId={contents.libraryBooks}
                koboChanges={contents.changes}
                onRemove={(ids, report) => changes.remove(device, ids, report)}
                onUpdate={(ids) => changes.update(device, ids)}
                onLibraryChanged={refresh}
                onBooksAdded={(ids) => {
                  void refresh().then(() => reviews.add(ids, [], "kobo"));
                }}
                about={aboutOpen}
                onAboutChange={setAboutOpen}
                onRevert={() => show("reverting", "kobo")}
                active={view.active === "device"}
                onShow={() => view.show("device")}
                onChanged={() => {
                  void refreshCopies(device);
                  if (device.capabilities.native_collections)
                    void contents.refreshCollections(device);
                }}
                onEjected={() => {
                  changes.ejected(
                    isKindle(device)
                      ? "Ejected. You can unplug your Kindle."
                      : "Ejected. Unplug your Kobo; it will refresh its library.",
                  );
                }}
              />
            )}
          </div>
        )}
        <div
          className="tab-panel"
          role="tabpanel"
          aria-label="Library"
          hidden={view.active !== "library"}
        >
          <div className="body">
            <main className="content">
              {books.length > 0 && (
                <LibraryToolbar
                  listing={listing}
                  total={books.length}
                  selected={selected.size}
                  connected={device !== null}
                  deviceName={deviceName}
                  onFilter={changeFilter}
                  onSearchInside={actions.searchInside}
                  toolsButton={toolsButton}
                  toolsOpen={dialogs.open.tools ?? false}
                  onTools={() => show("tools")}
                  onTuneUp={() => show("tuningUp")}
                  busy={busy !== null}
                />
              )}
              <LibraryBooks
                listing={listing}
                loaded={loaded}
                total={books.length}
                deviceName={deviceName}
                stateOf={contents.stateOf}
                statuses={device && transfers.statuses}
                selected={selected}
                onSelect={onSelect}
                onShiftSelect={onShiftSelect}
                onNavigate={clearAnchor}
                onDeselect={deselect}
                onClearFilters={() => changeFilter(NO_FILTER)}
                onSearchInside={actions.searchInside}
                adding={{
                  onFiles: actions.addFiles,
                  onComicFolder: actions.addComicFolder,
                  onCalibre: () => show("calibre"),
                  busy: busy !== null,
                }}
              />
            </main>
            <DetailsPanel
              books={selectedBooks}
              version={enhanced}
              canUpscale={canUpscale}
              onSave={save}
              onChanged={onEdited}
              onEnhance={(id) => show("enhancing", [id])}
              onGoodreadsChanged={() => void library.refreshGoodreads()}
              onClose={closeDetails}
            />
          </div>

          <LibraryFooter
            device={device}
            selected={selected.size}
            toSend={toSend.length}
            toUpdate={toUpdate.length}
            alreadyThere={alreadyThere.length}
            ejectShowsChanges={contents.ejectShowsChanges}
            collections={contents.collections}
            sending={sending}
            onNewCollection={() => show("newCollection")}
            email={email}
            actions={actions}
            busy={busy}
            importing={importing}
            batch={transfers.batch}
            reviewing={reviews.current !== undefined}
          >
            <LibraryStatus
              operation={bookOperation}
              offer={reviews.offer}
              onAccept={reviews.acceptOffer}
              onDecline={reviews.declineOffer}
              notice={notice}
            />
          </LibraryFooter>
        </div>
      </div>
      {setup.open && (
        <SetupFlow
          device={device}
          libraryBooks={books.length}
          onKobo={onDevice.size}
          adding={importing}
          onLibraryChanged={refresh}
          onChooseFiles={actions.addFiles}
          onChooseComicFolder={actions.addComicFolder}
          onCalibre={() => show("calibre")}
          onGoodreads={() => show("goodreads")}
          onFinish={(outcome) => {
            setup.finish(outcome);
            view.show("library");
          }}
        />
      )}
      {dialogs.open.tools && (
        <LibraryToolsWindow
          actions={actions}
          show={show}
          books={books.length}
          shown={visible.length}
          selected={selected.size}
          busy={busy !== null}
          onClose={closeTools}
        />
      )}
      <LibraryDialogs
        dialogs={dialogs}
        library={library}
        device={device}
        contents={contents}
        transfers={transfers}
        collecting={alreadyThere.length}
        onNewCollection={sending.addToCollection}
        onExport={(ids, request) =>
          void runExport(ids, request, { runBookOperation, setWorking, notify })
        }
        onAdded={reviews.add}
        onShowBook={(id) => {
          view.show("library");
          setSelected(new Set([id]));
        }}
        onReverted={deselect}
        onFixed={onFixed}
        onEnhanced={onEnhanced}
        notify={notify}
      />
      <BookReviews
        dialogs={dialogs}
        library={library}
        reviews={reviews}
        device={device}
        writable={writable}
        contents={contents}
        changes={changes}
        transfers={transfers}
        canUpscale={canUpscale}
        prepareRemove={prepareRemoval}
        onSend={sending.sendReviewed}
        onFixed={onFixed}
        onEnhanced={onEnhanced}
      />
    </div>
  );
}
