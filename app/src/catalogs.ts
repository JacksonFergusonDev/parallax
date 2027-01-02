// The online catalogues comics are looked up in.
import type { Catalog, Catalogs } from "./api/bindings";

/** Typed from the Rust, so tsc fails if a name or scheme differs from it. */
export const CATALOGS: Catalogs = {
  mangainfo: { name: "Mangainfo", scheme: "mangainfo-url" },
  metron: { name: "Metron", scheme: "metron-url" },
};

/** The catalogue a book's identifier of this scheme links to, if any. */
export const catalogOfScheme = (scheme: string | null): Catalog | undefined =>
  (Object.keys(CATALOGS) as Catalog[]).find(
    (catalog) => CATALOGS[catalog].scheme === scheme,
  );
