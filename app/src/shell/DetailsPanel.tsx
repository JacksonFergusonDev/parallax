import { BookOpen } from "lucide-react";
import type { BookId, MetadataEdit } from "../api/bindings";
import type { Book } from "../api/library";
import { EditPanel } from "../components/EditPanel";
import { usePanelBook } from "../panelBook";

interface Props {
  /** The selected books; the details are for one at a time. */
  books: Book[];
  /** Changes when the book's details must be loaded again. */
  version: number;
  canUpscale: boolean;
  onSave: (id: BookId, edit: MetadataEdit) => Promise<void>;
  onChanged: (book: Book) => void;
  onEnhance: (id: BookId) => void;
  onGoodreadsChanged: () => void;
  onClose: () => void;
}

/** Beside the library, always there so that selecting a book moves nothing. */
export function DetailsPanel({
  books,
  version,
  canUpscale,
  onSave,
  onChanged,
  onEnhance,
  onGoodreadsChanged,
  onClose,
}: Props) {
  const panel = usePanelBook(books.length === 1 ? books[0] : null);
  return (
    <div className="panel-slot">
      {panel ? (
        <EditPanel
          key={`${panel.book.id}-${version}`}
          book={panel.book}
          cover={panel.cover}
          canUpscale={canUpscale}
          onSave={onSave}
          onEnhance={onEnhance}
          onGoodreadsChanged={onGoodreadsChanged}
          onChanged={onChanged}
          onClose={onClose}
        />
      ) : (
        <aside className="panel panel-empty" aria-label="Book details">
          <BookOpen aria-hidden="true" />
          <h2>
            {books.length > 1
              ? `${books.length} books selected`
              : books.length === 1
                ? "Loading book details…"
                : "Select a book"}
          </h2>
          <p className="muted">
            {books.length > 1
              ? "Select one book to view and edit its details."
              : "View and edit its details here."}
          </p>
        </aside>
      )}
    </div>
  );
}
