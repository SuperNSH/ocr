import type { OcrBackend } from "./backend";
import { asOcrError, ocrError, type OcrError } from "./errors";
import { validateImageInput, type ImageInput } from "./input";
import { SCRIPT_LANGUAGES, type RecognitionOptions, type Script } from "./options";
import { rustBackend } from "./rust";
import type { RecognizedText } from "./text";

export interface RecognizeArgs {
  image: ImageInput;
  options?: RecognitionOptions;
}

type Outcome = { ok: true; value: RecognizedText } | { ok: false; error: OcrError };

const LONGEST_TIMER_MS = 2_147_483_647;

export class TextRecognizer {
  private readonly backend: OcrBackend;
  private readonly script: Script;
  private closed = false;
  private readonly pending = new Set<(outcome: Outcome) => void>();

  constructor(options: { backend?: OcrBackend; script?: Script } = {}) {
    this.backend = options.backend ?? rustBackend();
    this.script = options.script ?? "latin";
  }

  async supportedLanguages(): Promise<string[]> {
    try {
      return await this.backend.supportedLanguages();
    } catch (error: unknown) {
      throw asOcrError(error);
    }
  }

  processImage(image: ImageInput, options: RecognitionOptions = {}): Promise<RecognizedText> {
    try {
      validateImageInput(image);
      if (options.timeoutMs !== undefined && !(options.timeoutMs > 0 && Number.isFinite(options.timeoutMs))) {
        throw ocrError("ERR_OCR_INVALID_ARGUMENT");
      }
      if (options.languages?.some((tag) => tag.trim() === "")) {
        throw ocrError("ERR_OCR_INVALID_ARGUMENT");
      }
      if (options.script !== undefined && !(options.script in SCRIPT_LANGUAGES)) {
        throw ocrError("ERR_OCR_INVALID_ARGUMENT");
      }
      if (this.closed) throw ocrError("ERR_OCR_CLOSED");
    } catch (error: unknown) {
      return Promise.reject(error);
    }
    const effective = this.optionsFor(options);
    return new Promise<RecognizedText>((resolve, reject) => {
      let settled = false;
      let timer: ReturnType<typeof setTimeout> | null = null;
      const settle = (outcome: Outcome) => {
        if (settled) return;
        settled = true;
        if (timer !== null) clearTimeout(timer);
        this.pending.delete(settle);
        if (outcome.ok) resolve(outcome.value);
        else reject(outcome.error);
      };
      this.pending.add(settle);
      if (effective.timeoutMs !== undefined) {
        timer = setTimeout(() => {
          settle({ ok: false, error: ocrError("ERR_OCR_TIMEOUT") });
        }, effective.timeoutMs);
      }
      let running: Promise<RecognizedText>;
      try {
        running = this.backend.processImage(image, effective);
      } catch (error: unknown) {
        running = Promise.reject(error);
      }
      running.then(
        (value) => settle({ ok: true, value }),
        (error: unknown) => settle({ ok: false, error: asOcrError(error) }),
      );
    });
  }

  async cancel(): Promise<boolean> {
    return this.drain();
  }

  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    await this.drain();
    await this.backend.close();
  }

  private optionsFor(options: RecognitionOptions): RecognitionOptions {
    const effective: RecognitionOptions = { script: options.script ?? this.script };
    if (options.languages !== undefined && options.languages.length > 0) {
      effective.languages = [...options.languages];
    }
    if (options.timeoutMs !== undefined) {
      effective.timeoutMs = Math.min(Math.ceil(options.timeoutMs), LONGEST_TIMER_MS);
    }
    return effective;
  }

  private async drain(): Promise<boolean> {
    const settles = [...this.pending];
    this.pending.clear();
    for (const settle of settles) settle({ ok: false, error: ocrError("ERR_OCR_CANCELLED") });
    if (settles.length > 0) await this.backend.cancel();
    return settles.length > 0;
  }
}
