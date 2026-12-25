// Heights of the rows (or headings) of a windowed list: measured where they've
// been drawn, estimated elsewhere.

import { type Key } from "react";

export class RowHeights {
  private heights = new Map<Key, number>();
  /** How many of the measured have each height. */
  private tally = new Map<number, number>();
  private common: number | null = null;

  set(key: Key, height: number) {
    // Finer than any layout differs by; keeps float noise out of the tally.
    const h = Math.round(height * 64) / 64;
    const old = this.heights.get(key);
    if (old === h) return;
    if (old !== undefined) this.tally.set(old, this.tally.get(old)! - 1);
    this.heights.set(key, h);
    this.tally.set(h, (this.tally.get(h) ?? 0) + 1);
    this.common = null;
  }

  get(key: Key): number {
    return this.heights.get(key) ?? this.estimate();
  }

  /** The most common height seen (the smallest of equals), which doesn't
   * depend on which was measured first. */
  estimate(): number {
    if (this.common === null) {
      let best = 0;
      let most = 0;
      for (const [height, count] of this.tally) {
        if (count > most || (count === most && count && height < best)) {
          best = height;
          most = count;
        }
      }
      this.common = best;
    }
    return this.common;
  }

  clear() {
    this.heights.clear();
    this.tally.clear();
    this.common = null;
  }
}

/** The heights of one list's rows and headings, good for one layout. */
export class ListHeights {
  readonly rows = new RowHeights();
  readonly headings = new RowHeights();
  private layout = "";

  /** Forgets everything if the list is now laid out differently (another
   * width or number of columns), and says whether it did. */
  relay(layout: string): boolean {
    if (layout === this.layout) return false;
    this.layout = layout;
    this.rows.clear();
    this.headings.clear();
    return true;
  }
}
