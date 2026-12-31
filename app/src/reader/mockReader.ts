// Browser-only stand-in for Rust, so the reader can be developed with
// `pnpm dev` at /reader.html. Never part of the app bundle.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

const PARAGRAPH =
  "<p>The quick brown fox jumps over the lazy dog near the riverbank at dusk, while the reader turns another page and wonders how the sentence will end.</p>";

const SAMPLE_MAP_SVG =
  "data:image/svg+xml;charset=utf-8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="480" height="320" viewBox="0 0 480 320">' +
      '<rect width="480" height="320" fill="#f1e4cc"/>' +
      '<path d="M40 240 Q160 120 260 180 T440 80" fill="none" stroke="#856015" stroke-width="6"/>' +
      '<circle cx="140" cy="170" r="14" fill="#29271f"/>' +
      '<circle cx="340" cy="120" r="14" fill="#29271f"/>' +
      '<text x="240" y="290" text-anchor="middle" font-family="sans-serif" font-size="18" fill="#29271f">Harbor Approach Map</text>' +
      "</svg>",
  );

const chapter = (
  title: string,
  page: number,
  withFigure = false,
) => `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>${title}</title></head><body>
<h1>${title}</h1>
<p><span epub:type="pagebreak" id="p${page}"/>A sentence with a note.<a epub:type="noteref" href="notes.xhtml#n${page}">${page}</a> Then the story goes on.</p>
${withFigure ? `<figure><img src="${SAMPLE_MAP_SVG}" alt="Map of the harbor approach" width="480" height="320"/><figcaption>Map of the harbor approach at dusk.</figcaption></figure>` : ""}
${PARAGRAPH.repeat(30)}<p><span epub:type="pagebreak" id="p${page + 1}"/></p>${PARAGRAPH.repeat(30)}
</body></html>`;

const NOTES = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Notes</title></head><body>
<h1>Notes</h1>
<aside epub:type="footnote" id="n1"><p>The first note, shown over the page.</p></aside>
<aside epub:type="footnote" id="n3"><p>The second note, from chapter two.</p></aside>
</body></html>`;

const FILES: Record<string, string> = {
  "META-INF/container.xml": `<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>`,
  "book.opf": `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">mock</dc:identifier><dc:title>A Sample Book</dc:title><dc:language>en</dc:language></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/><item id="notes" href="notes.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="one"/><itemref idref="two"/><itemref idref="notes" linear="no"/></spine></package>`,
  "nav.xhtml": `<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol><li><a href="one.xhtml">Chapter one</a></li><li><a href="two.xhtml">Chapter two</a></li></ol></nav><nav epub:type="page-list"><ol><li><a href="one.xhtml#p1">1</a></li><li><a href="one.xhtml#p2">2</a></li><li><a href="two.xhtml#p3">3</a></li><li><a href="two.xhtml#p4">4</a></li></ol></nav></body></html>`,
  "one.xhtml": chapter("Chapter one", 1, true),
  "two.xhtml": chapter("Chapter two", 3),
  "notes.xhtml": NOTES,
};

const MOCK_DICTIONARY: Record<
  string,
  {
    lemma: string;
    groups: {
      partOfSpeech: "noun" | "verb" | "adjective" | "adverb";
      senses: { definition: string; examples: string[]; synonyms: string[] }[];
    }[];
  }
> = {
  fox: {
    lemma: "fox",
    groups: [
      {
        partOfSpeech: "noun",
        senses: [
          {
            definition:
              "alert carnivorous mammal with pointed muzzle and ears and a bushy tail",
            examples: ["The fox trotted along the riverbank at dusk."],
            synonyms: ["reynard"],
          },
        ],
      },
    ],
  },
  riverbank: {
    lemma: "riverbank",
    groups: [
      {
        partOfSpeech: "noun",
        senses: [
          {
            definition: "the bank of a river",
            examples: ["They walked beside the quiet riverbank."],
            synonyms: ["riverside"],
          },
        ],
      },
    ],
  },
  dusk: {
    lemma: "dusk",
    groups: [
      {
        partOfSpeech: "noun",
        senses: [
          {
            definition: "the time of day immediately following sunset",
            examples: ["Lanterns came on at dusk."],
            synonyms: ["twilight", "gloaming", "nightfall"],
          },
        ],
      },
    ],
  },
  jump: {
    lemma: "jump",
    groups: [
      {
        partOfSpeech: "verb",
        senses: [
          {
            definition:
              "move forward by leaps and bounds; spring off the ground",
            examples: ["The fox jumps over the lazy dog."],
            synonyms: ["leap", "bound", "spring"],
          },
        ],
      },
    ],
  },
  sentence: {
    lemma: "sentence",
    groups: [
      {
        partOfSpeech: "noun",
        senses: [
          {
            definition:
              "a string of words satisfying the grammatical rules of a language",
            examples: ["He paused at the end of the sentence."],
            synonyms: [],
          },
        ],
      },
    ],
  },
};

function mockDefine(raw: string) {
  const cleaned = raw
    .trim()
    .replace(/^[^a-zA-Z]+|[^a-zA-Z]+$/g, "")
    .toLowerCase();
  const key =
    cleaned in MOCK_DICTIONARY
      ? cleaned
      : cleaned.endsWith("s") && cleaned.slice(0, -1) in MOCK_DICTIONARY
        ? cleaned.slice(0, -1)
        : null;
  if (!key) return null;
  const entry = MOCK_DICTIONARY[key];
  return {
    query: raw.trim(),
    matched: cleaned,
    entries: [
      {
        lemma: entry.lemma,
        displayLemma: entry.lemma,
        groups: entry.groups,
      },
    ],
  };
}

interface MockHighlight {
  id: number;
  created_at: string;
  updated_at: string;
  [key: string]: unknown;
}

const comicPages = [
  { width: 560, height: 780 },
  { width: 560, height: 780 },
  { width: 560, height: 780 },
  { width: 1100, height: 780 },
  { width: 560, height: 780 },
  { width: 560, height: 1760 },
];

function comicRaster(index: number) {
  const { width, height } = comicPages[index];
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "#faf3dd";
  ctx.fillRect(0, 0, width, height);
  for (let y = 12; y < height - 12; y += 246) {
    ctx.fillStyle = ["#395e59", "#67455d", "#41638b"][index % 3];
    ctx.fillRect(12, y, width - 24, Math.min(228, height - y - 12));
    ctx.fillStyle = "#faf3dd";
    ctx.beginPath();
    ctx.arc(width * 0.65, y + 76, 42, 0, 2 * Math.PI);
    ctx.fill();
  }
  return Uint8Array.from(atob(canvas.toDataURL().split(",")[1]), (c) =>
    c.charCodeAt(0),
  ).buffer;
}

export function installMockReader() {
  mockWindows("reader-1");
  let highlights: MockHighlight[] = [];
  let nextId = 1;
  const params = new URLSearchParams(location.search);
  const comic = params.has("comic");
  mockIPC((command, args) => {
    const encoder = new TextEncoder();
    switch (command) {
      case "reader_book":
        return {
          title: comic ? "The Glass Harbor" : "A Sample Book",
          comic: comic
            ? {
                direction: "rtl",
                cover: 0,
                pages: comicPages,
                chapters: [
                  { page: 0, title: "The Harbor" },
                  { page: 3, title: "Out Beyond the Breakwater" },
                ],
              }
            : undefined,
          entries: Object.entries(FILES).map(([name, text]) => ({
            name,
            size: text.length,
          })),
          sections: comic
            ? []
            : [
                {
                  href: "one.xhtml",
                  words: 1515,
                  is_image_page: false,
                  linear: true,
                },
                {
                  href: "two.xhtml",
                  words: 1515,
                  is_image_page: false,
                  linear: true,
                },
                {
                  href: "notes.xhtml",
                  words: 16,
                  is_image_page: false,
                  linear: false,
                },
              ],
          position: null,
          // ?place=<json> previews opening at a passage.
          place: JSON.parse(params.get("place") ?? "null") ?? undefined,
          settings: { fontSize: 100, theme: "auto" },
          // ?appTheme=sepia previews the reader under another app theme.
          app_theme: params.get("appTheme") ?? "system",
        };
      case "reader_entry": {
        const { name } = args as { name: string };
        if (comic) return comicRaster(Number(name.split("/").at(-1)));
        return encoder.encode(FILES[name]).buffer;
      }
      case "reader_highlights":
        return highlights;
      case "reader_save_highlight": {
        const { id, highlight } = args as {
          id: number | null;
          highlight: Record<string, unknown>;
        };
        const now = new Date().toISOString();
        const old = highlights.find((h) => h.id === id);
        const saved: MockHighlight = {
          ...highlight,
          id: old?.id ?? nextId++,
          created_at: old?.created_at ?? now,
          updated_at: now,
        };
        highlights = [...highlights.filter((h) => h.id !== saved.id), saved];
        return saved;
      }
      case "reader_delete_highlight": {
        const { id } = args as { id: number };
        highlights = highlights.filter((h) => h.id !== id);
        return null;
      }
      case "reader_define": {
        const { query } = args as { query: string };
        return mockDefine(query);
      }
      default:
        return null;
    }
  });
}
