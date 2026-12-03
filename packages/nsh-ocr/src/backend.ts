import type { ImageInput } from "./input";
import type { RecognitionOptions } from "./options";
import type { RecognizedText } from "./text";

export interface OcrBackend {
  supportedLanguages(): Promise<string[]>;
  processImage(image: ImageInput, options: RecognitionOptions): Promise<RecognizedText>;
  cancel(): Promise<boolean>;
  close(): Promise<void>;
}
