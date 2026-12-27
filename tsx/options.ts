export type Script = "latin" | "chinese" | "devanagari" | "japanese" | "korean";

export const SCRIPT_LANGUAGES: Record<Script, string> = {
  latin: "en-US",
  chinese: "zh-Hans",
  devanagari: "hi-IN",
  japanese: "ja-JP",
  korean: "ko-KR",
};

export interface RecognitionOptions {
  script?: Script;
  languages?: string[];
  timeoutMs?: number;
}
