// Ids for the mocks and tests to make up. Everywhere else they come from the
// app, already told apart.
import type {
  BookId,
  CalibreId,
  ContentId,
  DeviceAddress,
  DevicePath,
  DeviceSerial,
  FileHash,
  HighlightId,
  KoReaderBookId,
  RuleId,
} from "../api/bindings";

export const bookId = (id: number) => id as BookId;
export const bookIds = (...ids: number[]) => ids as BookId[];
export const calibreId = (id: number) => id as CalibreId;
export const ruleId = (id: number) => id as RuleId;
export const highlightId = (id: number) => id as HighlightId;
export const koReaderBookId = (id: number) => id as KoReaderBookId;
export const contentId = (id: string) => id as ContentId;
export const contentIds = (...ids: string[]) => ids as ContentId[];
export const devicePath = (path: string) => path as DevicePath;
export const deviceAddress = (address: string) => address as DeviceAddress;
export const deviceSerial = (serial: string) => serial as DeviceSerial;
export const fileHash = (hash: string) => hash as FileHash;
