/** What just happened, shown in the library's footer until the next thing. */
export type Notice = { kind: "error" | "info"; text: string };

export type Notify = (notice: Notice | null) => void;
