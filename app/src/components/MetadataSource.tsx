import type { CatalogRecord } from "../api/bindings";
import { openMetadataSource } from "../api/metadata";
import { CATALOGS } from "../catalogs";

export function MetadataSource({
  catalog,
  url,
}: Pick<CatalogRecord, "catalog" | "url">) {
  const metron = catalog === "metron";
  return (
    <div className="metadata-source">
      <button className="link" onClick={() => void openMetadataSource(url)}>
        Data from {CATALOGS[catalog].name}
      </button>
      {metron && (
        <button
          className="link"
          onClick={() =>
            void openMetadataSource(
              "https://creativecommons.org/licenses/by-sa/4.0/",
            )
          }
        >
          CC BY-SA 4.0
        </button>
      )}
    </div>
  );
}
