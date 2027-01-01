import type { RefObject } from "react";
import { BookOpen, LibraryBig, Tablet } from "lucide-react";
import { tabList } from "../a11y/roving";
import type { DeviceInfo } from "../api/bindings";
import { DeviceBadge } from "../components/DeviceBadge";
import { brand } from "../device";
import { shortcut } from "../platform";
import type { View } from "../preferences";

interface Props {
  active: View;
  onView: (view: View) => void;
  device: DeviceInfo | null;
  onAbout: () => void;
  query: string;
  onQuery: (query: string) => void;
  onSearchInside: () => void;
  searchRef: RefObject<HTMLInputElement | null>;
}

/** The window's views, the search that runs through them, and the device. */
export function TopBar({
  active,
  onView,
  device,
  onAbout,
  query,
  onQuery,
  onSearchInside,
  searchRef,
}: Props) {
  return (
    <header className="topbar">
      <h1 className="brand">
        <img src="/parallax.svg" alt="" />
        <span>Parallax</span>
      </h1>
      <div className="tabs" role="tablist" aria-label="View" ref={tabList}>
        <button
          role="tab"
          aria-selected={active === "library"}
          title={`Library (${shortcut("1")})`}
          className={active === "library" ? "active" : ""}
          onClick={() => onView("library")}
        >
          <LibraryBig />
          Library
        </button>
        {device && (
          <button
            role="tab"
            aria-selected={active === "device"}
            title={`On ${brand(device)} (${shortcut("2")})`}
            className={active === "device" ? "active" : ""}
            onClick={() => onView("device")}
          >
            <Tablet />
            On {brand(device)}
          </button>
        )}
        <button
          role="tab"
          aria-selected={active === "reading"}
          title={`Reading (${shortcut("3")})`}
          className={active === "reading" ? "active" : ""}
          onClick={() => onView("reading")}
        >
          <BookOpen />
          Reading
        </button>
      </div>
      <input
        ref={searchRef}
        className="search"
        type="search"
        aria-label="Search"
        placeholder={`Search title, author, series, tag  (${shortcut("F")})`}
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        onKeyDown={(e) => {
          // While composing, Enter picks a candidate.
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter" && query.trim()) onSearchInside();
        }}
      />
      <DeviceBadge device={device} onOpen={onAbout} />
    </header>
  );
}
