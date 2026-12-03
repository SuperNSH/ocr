import { ocrError } from "./errors";

export type RgbaImage = { width: number; height: number; data: Uint8Array };

export type ImageInput = { path: string } | { encoded: Uint8Array } | RgbaImage;

export function validateImageInput(image: ImageInput): void {
  if ("path" in image) {
    if (image.path.trim() === "") throw ocrError("ERR_OCR_INVALID_IMAGE");
    return;
  }
  if ("encoded" in image) {
    if (image.encoded.length === 0) throw ocrError("ERR_OCR_INVALID_IMAGE");
    return;
  }
  if (!("width" in image && "height" in image && "data" in image)) throw ocrError("ERR_OCR_INVALID_IMAGE");
  if (!(image.width > 0) || !(image.height > 0) || image.data.length !== image.width * image.height * 4) {
    throw ocrError("ERR_OCR_INVALID_IMAGE");
  }
}
