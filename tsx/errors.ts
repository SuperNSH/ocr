export type OcrErrorCode =
  | "ERR_OCR_NOT_AVAILABLE"
  | "ERR_OCR_UNSUPPORTED_LANGUAGE"
  | "ERR_OCR_MODEL_NOT_LOADED"
  | "ERR_OCR_INVALID_IMAGE"
  | "ERR_OCR_INVALID_ARGUMENT"
  | "ERR_OCR_IO_FAILED"
  | "ERR_OCR_CLOSED"
  | "ERR_OCR_CANCELLED"
  | "ERR_OCR_TIMEOUT"
  | "ERR_OCR_BACKEND";

export const MESSAGES: Record<OcrErrorCode, string> = {
  ERR_OCR_NOT_AVAILABLE: "Text recognition is not available on this device.",
  ERR_OCR_UNSUPPORTED_LANGUAGE: "This script is not supported by this recognizer.",
  ERR_OCR_MODEL_NOT_LOADED: "The recognition model files were not provided or are incompatible.",
  ERR_OCR_INVALID_IMAGE: "The image is empty, unreadable, or has the wrong shape.",
  ERR_OCR_INVALID_ARGUMENT: "An argument is empty or not allowed on this platform.",
  ERR_OCR_IO_FAILED: "The image file could not be read.",
  ERR_OCR_CLOSED: "This recognizer is closed.",
  ERR_OCR_CANCELLED: "The recognition was cancelled.",
  ERR_OCR_TIMEOUT: "The recognition timed out. Try again.",
  ERR_OCR_BACKEND: "The platform's recognition engine failed.",
};

const KNOWN = new Set<string>(Object.keys(MESSAGES));

export class OcrError extends Error {
  readonly code: OcrErrorCode;
  readonly status: number | undefined;

  constructor(code: OcrErrorCode, status?: number) {
    super(MESSAGES[code]);
    this.name = "OcrError";
    this.code = code;
    this.status = status;
  }
}

export function ocrError(code: OcrErrorCode, status?: number): OcrError {
  return new OcrError(code, status);
}

export function asOcrError(error: unknown): OcrError {
  if (error instanceof OcrError) return error;
  const raw = (error ?? {}) as { code?: unknown; message?: unknown; status?: unknown };
  const code = typeof raw.code === "string" ? raw.code : "";
  const status = typeof raw.status === "number" ? raw.status : undefined;
  const message = typeof raw.message === "string" ? raw.message : "";
  if (code === "ERR_NSH_HOST_ERROR") {
    const named = /^(ERR_OCR_[A-Z_]+): /.exec(message)?.[1];
    return named !== undefined && KNOWN.has(named)
      ? ocrError(named as OcrErrorCode)
      : ocrError("ERR_OCR_BACKEND");
  }
  return ocrError(KNOWN.has(code) ? (code as OcrErrorCode) : "ERR_OCR_BACKEND", status);
}
