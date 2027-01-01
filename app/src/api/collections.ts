// Collections on a device, and the rules that fill them.
import type { CollectionChange, RuleDraft } from "./bindings";
import { deviceTag, read, readCurrent, write } from "./cached";
import { inTurn } from "./saves";

export const listCollections = (mount: string) =>
  read("list_collections", { mount }, [deviceTag(mount)]);
export const changeCollections = (mount: string, changes: CollectionChange[]) =>
  write("change_collections", { mount, changes }, [deviceTag(mount)]);
export const mergeCollections = (mount: string) =>
  write("merge_collections", { mount }, [deviceTag(mount)]);
export const folderGroups = (mount: string) =>
  read("folder_groups", { mount }, [deviceTag(mount)]);
export const rulesList = () => readCurrent("rules_list", {}, ["rules"]);
/** Adds a rule, or with `id` changes that one. */
export const rulesSave = (id: number | null, rule: RuleDraft) =>
  inTurn(() => write("rules_save", { id, rule }, ["rules", "plans"]));
export const rulesDelete = (id: number) =>
  inTurn(() => write("rules_delete", { id }, ["rules", "plans"]));
export const rulesPreview = (mount: string) =>
  readCurrent("rules_preview", { mount }, [deviceTag(mount), "plans"]);
export const rulesApply = (mount: string) =>
  write("rules_apply", { mount }, [deviceTag(mount)]);
