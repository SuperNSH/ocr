import type { OcrBackend } from "./backend";
import { ocrError, type OcrErrorCode } from "./errors";
import type { ImageInput } from "./input";
import type { RecognitionOptions } from "./options";
import type { RecognizedText } from "./text";

export interface MemoryOcrConfig {
  supportedLanguages?: string[] | OcrErrorCode;
  failNext?: OcrErrorCode;
}

export interface MemoryOcr extends OcrBackend {
  finishRecognition(answer: RecognizedText | OcrErrorCode): boolean;
  pending(): boolean;
  started(): number;
  cancels(): number;
  lastImage(): ImageInput | undefined;
  lastOptions(): RecognitionOptions | undefined;
}

export function memoryBackend(config: MemoryOcrConfig = {}): MemoryOcr {
  let failNext = config.failNext ?? null;
  const waiting: Array<(answer: RecognizedText | OcrErrorCode) => void> = [];
  let started = 0;
  let cancels = 0;
  let image: ImageInput | undefined;
  let options: RecognitionOptions | undefined;

  return {
    supportedLanguages: async () => {
      if (typeof config.supportedLanguages === "string") throw ocrError(config.supportedLanguages);
      return [...(config.supportedLanguages ?? ["en-US"])];
    },
    processImage: (nextImage: ImageInput, nextOptions: RecognitionOptions) => {
      image = nextImage;
      options = nextOptions;
      if (failNext !== null) {
        const code = failNext;
        failNext = null;
        return Promise.reject(ocrError(code));
      }
      started += 1;
      return new Promise<RecognizedText>((resolve, reject) => {
        waiting.push((answer) => {
          if (typeof answer === "string") reject(ocrError(answer));
          else resolve(answer);
        });
      });
    },
    cancel: async () => {
      cancels += 1;
      return waiting.length > 0;
    },
    close: async () => {
    },
    finishRecognition: (answer) => {
      const done = waiting.shift();
      done?.(answer);
      return done !== undefined;
    },
    pending: () => waiting.length > 0,
    started: () => started,
    cancels: () => cancels,
    lastImage: () => image,
    lastOptions: () => options,
  };
}
