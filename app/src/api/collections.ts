// Collections on a device, and the rules that fill them.
import type {
  CollectionChange,
  DeviceAddress,
  RuleDraft,
  RuleId,
} from "./bindings";
import { deviceTag, read, readCurrent, write } from "./cached";
import { inTurn } from "./saves";

export const listCollections = (mount: DeviceAddress) =>
  read("list_collections", { mount }, [deviceTag(mount)]);
export const changeCollections = (
  mount: DeviceAddress,
  changes: CollectionChange[],
) => write("change_collections", { mount, changes }, [deviceTag(mount)]);
export const mergeCollections = (mount: DeviceAddress) =>
  write("merge_collections", { mount }, [deviceTag(mount)]);
export const folderGroups = (mount: DeviceAddress) =>
  read("folder_groups", { mount }, [deviceTag(mount)]);
export const rulesList = () => readCurrent("rules_list", {}, ["rules"]);
/** Adds a rule, or with `id` changes that one. */
export const rulesSave = (id: RuleId | null, rule: RuleDraft) =>
  inTurn(() => write("rules_save", { id, rule }, ["rules", "plans"]));
export const rulesDelete = (id: RuleId) =>
  inTurn(() => write("rules_delete", { id }, ["rules", "plans"]));
export const rulesPreview = (mount: DeviceAddress) =>
  readCurrent("rules_preview", { mount }, [deviceTag(mount), "plans"]);
export const rulesApply = (mount: DeviceAddress) =>
  write("rules_apply", { mount }, [deviceTag(mount)]);
