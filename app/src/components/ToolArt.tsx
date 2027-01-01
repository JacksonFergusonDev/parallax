// Small drawings of what each library tool does, in the style of the empty
// library's shelf. Their colours are the classes in toolArt.css, so they keep
// their contrast in every theme.

type Tone = "rust" | "navy" | "gold" | "green" | "wine" | "paper";

/** A book, card or label. */
function Block({
  x,
  y,
  w,
  h,
  tone,
  faded,
}: {
  x: number;
  y: number;
  w: number;
  h: number;
  tone: Tone;
  faded?: boolean;
}) {
  return (
    <rect
      className={`art-${tone}${faded ? " art-faded" : ""}`}
      x={x}
      y={y}
      width={w}
      height={h}
      rx="1.5"
    />
  );
}

const Line = ({ d, quiet }: { d: string; quiet?: boolean }) => (
  <path className={quiet ? "art-line quiet" : "art-line"} d={d} />
);

const Arrow = ({ x = 49 }: { x?: number }) => (
  <Line d={`M${x} 28h15m-6-6 6 6-6 6`} />
);

/** Three books standing on a shelf. */
const Shelf = ({ x }: { x: number }) => (
  <>
    <Block x={x} y={14} w={9} h={30} tone="rust" />
    <Block x={x + 10} y={20} w={7} h={24} tone="navy" />
    <Block x={x + 18} y={12} w={10} h={32} tone="gold" />
    <Line d={`M${x - 3} 46h34`} quiet />
  </>
);

const Tick = ({ x, y }: { x: number; y: number }) => (
  <>
    <circle className="art-green" cx={x} cy={y} r="11" />
    <path className="art-mark" d={`M${x - 5} ${y}l4 4 7-8`} />
  </>
);

const Star = ({ x }: { x: number }) => (
  <path
    className="art-gold"
    transform={`translate(${x} 21)`}
    d="M7 0l2.1 4.6 5 .6-3.7 3.4 1 4.9L7 11l-4.4 2.5 1-4.9L-.1 5.2l5-.6z"
  />
);

/** An e-reader with a page on its screen. */
const Reader = ({ x }: { x: number }) => (
  <>
    <Block x={x} y={8} w={28} h={40} tone="navy" />
    <Block x={x + 4} y={12} w={20} h={28} tone="paper" />
    <Line d={`M${x + 8} 19h12M${x + 8} 25h9M${x + 8} 31h11`} quiet />
  </>
);

const DRAWINGS = {
  /** A book with its details filled in. */
  metadata: (
    <>
      <Block x={22} y={9} w={27} h={38} tone="navy" />
      <Block x={27} y={16} w={17} h={3} tone="gold" />
      <Block x={27} y={22} w={11} h={3} tone="gold" />
      <Line d="M60 15h30M60 28h21M60 41h26" />
    </>
  ),
  /** Two copies of one book. */
  duplicates: (
    <>
      <Block x={34} y={7} w={26} h={36} tone="gold" />
      <Block x={50} y={13} w={26} h={36} tone="paper" />
      <Block x={52} y={15} w={22} h={32} tone="gold" />
    </>
  ),
  /** Three labels become one. */
  genres: (
    <>
      <Block x={12} y={10} w={26} h={9} tone="rust" />
      <Block x={12} y={24} w={19} h={9} tone="wine" />
      <Block x={12} y={38} w={30} h={9} tone="navy" />
      <Arrow x={50} />
      <Block x={74} y={22} w={30} h={12} tone="green" />
    </>
  ),
  /** A shelf that passes. */
  check: (
    <>
      <Shelf x={26} />
      <Tick x={76} y={28} />
    </>
  ),
  /** Books into a box. */
  export: (
    <>
      <Shelf x={12} />
      <Arrow x={50} />
      <Block x={74} y={18} w={30} h={28} tone="wine" />
      <Block x={86} y={18} w={5} h={28} tone="gold" />
      <Block x={72} y={13} w={34} h={7} tone="wine" />
    </>
  ),
  /** Back to an earlier book. */
  revert: (
    <>
      <Block x={46} y={13} w={22} h={32} tone="gold" faded />
      <Block x={62} y={9} w={26} h={38} tone="green" />
      <Line d="M22 26 14 18l8-8M14 18h13a9 9 0 0 1 0 18h-7" />
    </>
  ),
  /** One library's books into another's. */
  calibre: (
    <>
      <Shelf x={12} />
      <Arrow x={50} />
      <Block x={74} y={8} w={34} h={40} tone="paper" />
      <Block x={80} y={21} w={6} h={20} tone="rust" />
      <Block x={88} y={25} w={5} h={16} tone="navy" />
      <Block x={95} y={18} w={7} h={23} tone="gold" />
    </>
  ),
  /** A rated book. */
  goodreads: (
    <>
      <Block x={20} y={9} w={27} h={38} tone="wine" />
      <Star x={56} />
      <Star x={73} />
      <Star x={90} />
    </>
  ),
  /** Page images into a comic. */
  comic: (
    <>
      <Block x={12} y={9} w={16} h={21} tone="paper" />
      <Block x={19} y={17} w={16} h={21} tone="paper" />
      <Block x={26} y={25} w={16} h={21} tone="paper" />
      <Arrow x={51} />
      <Block x={75} y={9} w={28} h={38} tone="rust" />
      <Block x={79} y={13} w={9} h={13} tone="gold" />
      <Block x={90} y={13} w={9} h={13} tone="paper" />
      <Block x={79} y={29} w={20} h={14} tone="paper" />
    </>
  ),
  /** An untidy pile put straight. */
  "tune-up": (
    <>
      <g transform="rotate(-9 24 44)">
        <Block x={14} y={16} w={9} h={29} tone="rust" />
      </g>
      <g transform="rotate(16 34 44)">
        <Block x={28} y={20} w={8} h={25} tone="navy" faded />
      </g>
      <Arrow x={51} />
      <Shelf x={75} />
      <path
        className="art-gold"
        d="M57 4l1.8 4.2L63 10l-4.2 1.8L57 16l-1.8-4.2L51 10l4.2-1.8z"
      />
    </>
  ),
  /** A chain with a gap, and a page with a hole for its picture. */
  links: (
    <>
      <path
        className="art-line"
        d="M50 20H36a8 8 0 0 0 0 16h14M70 20h14a8 8 0 0 1 0 16H70"
      />
      <path className="art-line warn" d="M54 14l3 5M60 12v6M66 14l-3 5" />
      <path className="art-line warn" d="M54 42l3-5M60 44v-6M66 42l-3-5" />
    </>
  ),
  /** A blocky cover beside a sharp one. */
  covers: (
    <>
      <Block x={18} y={9} w={27} h={38} tone="navy" />
      <Block x={22} y={16} w={9} h={9} tone="gold" faded />
      <Block x={31} y={25} w={9} h={9} tone="gold" faded />
      <Block x={22} y={34} w={9} h={9} tone="gold" faded />
      <Arrow x={52} />
      <Block x={75} y={9} w={27} h={38} tone="navy" />
      <circle className="art-gold" cx="88.5" cy="24" r="8" />
      <Block x={80} y={38} w={17} h={3} tone="gold" />
    </>
  ),
  /** A book with nobody's name on it. */
  authors: (
    <>
      <Block x={24} y={9} w={27} h={38} tone="green" />
      <Block x={29} y={16} w={17} h={3} tone="gold" />
      <path className="art-mark dashed" d="M29 39h17" />
      <circle className="art-wine" cx="77" cy="20" r="7" />
      <path className="art-wine" d="M63 46c0-9 6-15 14-15s14 6 14 15z" />
    </>
  ),
  /** Books copied from a Kobo onto the shelf. */
  "to-library": (
    <>
      <Reader x={14} />
      <Arrow x={51} />
      <Shelf x={75} />
    </>
  ),
  /** Rules sorting books into collections. */
  rules: (
    <>
      <circle className="art-rust" cx="16" cy="15" r="3.5" />
      <Line d="M25 15h18" />
      <circle className="art-gold" cx="16" cy="28" r="3.5" />
      <Line d="M25 28h14" />
      <circle className="art-green" cx="16" cy="41" r="3.5" />
      <Line d="M25 41h18" />
      <Arrow x={51} />
      <Block x={74} y={10} w={30} h={9} tone="rust" />
      <Block x={74} y={24} w={30} h={9} tone="gold" />
      <Block x={74} y={38} w={30} h={9} tone="green" />
    </>
  ),
  /** Folders turned into collections. */
  folders: (
    <>
      <Block x={12} y={12} w={14} h={7} tone="gold" />
      <Block x={12} y={16} w={32} h={27} tone="gold" />
      <Arrow x={52} />
      <Shelf x={75} />
    </>
  ),
  /** Hidden macOS files cleared away. */
  clutter: (
    <>
      <Block x={22} y={11} w={22} h={28} tone="paper" faded />
      <Block x={32} y={17} w={22} h={28} tone="paper" faded />
      <path className="art-line warn" d="M37 25l12 12M49 25L37 37" />
      <Arrow x={61} />
      <Tick x={92} y={28} />
    </>
  ),
  /** Details about a connected e-reader. */
  "about-device": (
    <>
      <Reader x={22} />
      <circle className="art-gold" cx="68" cy="17" r="4" />
      <Line d="M77 17h21M64 29h30M64 40h22" />
    </>
  ),
} as const;

export type ToolDrawing = keyof typeof DRAWINGS;

/** What a library tool does, as a picture. Decorative: its button says it. */
export function ToolArt({ of }: { of: ToolDrawing }) {
  return (
    <span className="tool-art" aria-hidden="true">
      <svg viewBox="0 0 120 56">{DRAWINGS[of]}</svg>
    </span>
  );
}
