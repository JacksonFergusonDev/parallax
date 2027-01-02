// The windows' lists of what a setting can be. `pnpm typecheck` fails here when
// Rust allows a value a list leaves out.
import { expectTypeOf, test } from "vitest";
import type { AppTheme, SettingValues } from "../api/bindings";
import type { APP_THEMES } from "../design/theme";
import type { VIEWS } from "../preferences";
import type { LINE_HEIGHTS, STRENGTHS } from "./panes";

/** A strength list's values, without the null that means 100%. */
type Strength = Exclude<(typeof STRENGTHS)[number][0], null>;

test("each list has every value", () => {
  expectTypeOf<(typeof LINE_HEIGHTS)[number]>().toEqualTypeOf<
    SettingValues["kobo_layout_line_height"]
  >();
  expectTypeOf<Strength>().toEqualTypeOf<
    SettingValues["comic_colour_separation"]
  >();
  expectTypeOf<Strength>().toEqualTypeOf<
    SettingValues["comic_midtone_darkening"]
  >();
  expectTypeOf<(typeof VIEWS)[number]>().toEqualTypeOf<
    SettingValues["last_view"]
  >();
  expectTypeOf<
    (typeof APP_THEMES)[number]["value"]
  >().toEqualTypeOf<AppTheme>();
});
