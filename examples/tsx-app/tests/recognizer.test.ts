import { expect, test } from "nsh/test";
import {
  TextRecognizer,
  memoryBackend,
  type ImageInput,
  type RecognizedText,
  type Script,
} from "nsh-ocr";

function image(): ImageInput {
  return { encoded: new Uint8Array([1, 2, 3, 4]) };
}

function text(label: string): RecognizedText {
  return { text: label, blocks: [] };
}

async function settle(ready: () => boolean): Promise<void> {
  for (let turn = 0; turn < 50 && !ready(); turn += 1) await Promise.resolve();
  if (!ready()) throw new Error("the call never reached the backend");
}

function waited(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function guarded<T>(call: Promise<T>): Promise<T> {
  call.catch(() => {});
  return call;
}

test("a call resolves once with the recognized text", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = recognizer.processImage(image());
  await settle(() => backend.pending());
  expect(backend.started()).toBe(1);
  expect(backend.lastImage()).toEqual(image());
  expect(backend.finishRecognition(text("Hello, OCR"))).toBe(true);
  const answer = await call;
  expect(answer.text).toBe("Hello, OCR");
  expect(answer.blocks).toEqual([]);
  expect(backend.finishRecognition(text("again"))).toBe(false);
});

test("concurrent calls each resolve once", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const first = recognizer.processImage(image());
  await settle(() => backend.pending());
  const second = recognizer.processImage(image());
  await settle(() => backend.started() === 2);
  expect(backend.pending()).toBe(true);
  expect(backend.finishRecognition(text("both"))).toBe(true);
  expect(backend.finishRecognition(text("both"))).toBe(true);
  expect((await first).text).toBe("both");
  expect((await second).text).toBe("both");
  expect(backend.finishRecognition(text("third"))).toBe(false);
  expect(backend.started()).toBe(2);
});

test("cancel resolves pending calls with the cancelled code", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const first = guarded(recognizer.processImage(image()));
  await settle(() => backend.pending());
  const second = guarded(recognizer.processImage(image()));
  await settle(() => backend.started() === 2);
  expect(await recognizer.cancel()).toBe(true);
  await expect(first).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  await expect(second).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  expect(backend.cancels()).toBeGreaterThanOrEqual(1);
});

test("cancel with nothing pending reports false", async () => {
  const recognizer = new TextRecognizer({ backend: memoryBackend() });
  expect(await recognizer.cancel()).toBe(false);
});

test("a late answer after a cancel is dropped", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = guarded(recognizer.processImage(image()));
  await settle(() => backend.pending());
  expect(await recognizer.cancel()).toBe(true);
  await expect(call).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  expect(backend.cancels()).toBe(1);
  expect(backend.finishRecognition(text("late"))).toBe(true);
  const next = recognizer.processImage(image());
  await settle(() => backend.started() === 2);
  expect(backend.finishRecognition(text("after"))).toBe(true);
  expect((await next).text).toBe("after");
  expect(backend.finishRecognition(text("late again"))).toBe(false);
});

test("dropping the call asks the backend to cancel", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = recognizer.processImage(image());
  await settle(() => backend.pending());
  expect(backend.cancels()).toBe(0);
  expect(await recognizer.cancel()).toBe(true);
  expect(backend.cancels()).toBe(1);
  await expect(call).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  expect(backend.finishRecognition(text("late"))).toBe(true);
  const next = recognizer.processImage(image());
  await settle(() => backend.started() === 2);
  expect(backend.pending()).toBe(true);
  expect(backend.finishRecognition(text("after"))).toBe(true);
  expect((await next).text).toBe("after");
});

test("a timeout resolves with the timeout code and the late answer is dropped", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = guarded(recognizer.processImage(image(), { timeoutMs: 25 }));
  await settle(() => backend.pending());
  await waited(50);
  await expect(call).rejects.toMatchObject({ code: "ERR_OCR_TIMEOUT" });
  expect(backend.finishRecognition(text("late"))).toBe(true);
  const next = recognizer.processImage(image());
  await settle(() => backend.started() === 2);
  expect(backend.pending()).toBe(true);
  expect(backend.finishRecognition(text("after"))).toBe(true);
  expect((await next).text).toBe("after");
  expect(backend.finishRecognition(text("late again"))).toBe(false);
});

test("a zero timeout is refused as an invalid argument", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  await expect(recognizer.processImage(image(), { timeoutMs: 0 })).rejects.toMatchObject({
    code: "ERR_OCR_INVALID_ARGUMENT",
  });
  expect(backend.started()).toBe(0);
});

test("a script outside the five is refused as an invalid argument", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  await expect(
    recognizer.processImage(image(), { script: "cyrillic" as Script }),
  ).rejects.toMatchObject({ code: "ERR_OCR_INVALID_ARGUMENT" });
  expect(backend.started()).toBe(0);
});

test("a closed recognizer refuses processImage with the closed code", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  await recognizer.close();
  await expect(recognizer.processImage(image())).rejects.toMatchObject({ code: "ERR_OCR_CLOSED" });
  expect(backend.started()).toBe(0);
});

test("close is idempotent", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = recognizer.processImage(image());
  await settle(() => backend.pending());
  await recognizer.close();
  await recognizer.close();
  await expect(call).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  expect(backend.cancels()).toBe(1);
  await expect(recognizer.processImage(image())).rejects.toMatchObject({ code: "ERR_OCR_CLOSED" });
});

test("close resolves in-flight calls as cancelled", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const first = guarded(recognizer.processImage(image()));
  await settle(() => backend.pending());
  const second = guarded(recognizer.processImage(image()));
  await settle(() => backend.started() === 2);
  await recognizer.close();
  await expect(first).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  await expect(second).rejects.toMatchObject({ code: "ERR_OCR_CANCELLED" });
  expect(backend.cancels()).toBeGreaterThanOrEqual(1);
  await expect(recognizer.processImage(image())).rejects.toMatchObject({ code: "ERR_OCR_CLOSED" });
});

test("named languages reach the backend and a blank one is refused", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  await expect(recognizer.processImage(image(), { languages: ["fr-FR", " "] })).rejects.toMatchObject({
    code: "ERR_OCR_INVALID_ARGUMENT",
  });
  expect(backend.started()).toBe(0);
  const call = recognizer.processImage(image(), { languages: ["fr-FR", "ru"] });
  await settle(() => backend.pending());
  expect(backend.lastOptions()?.languages).toEqual(["fr-FR", "ru"]);
  expect(backend.finishRecognition(text("bonjour"))).toBe(true);
  expect((await call).text).toBe("bonjour");
});

test("a fractional timeout is rounded up to whole milliseconds", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  const call = recognizer.processImage(image(), { timeoutMs: 60000.5 });
  await settle(() => backend.pending());
  expect(backend.lastOptions()?.timeoutMs).toBe(60001);
  expect(backend.finishRecognition(text("done"))).toBe(true);
  expect((await call).text).toBe("done");
});

test("an endless timeout is refused as an invalid argument", async () => {
  const backend = memoryBackend();
  const recognizer = new TextRecognizer({ backend });
  for (const timeoutMs of [Infinity, NaN, -1]) {
    await expect(recognizer.processImage(image(), { timeoutMs })).rejects.toMatchObject({
      code: "ERR_OCR_INVALID_ARGUMENT",
    });
  }
  expect(backend.started()).toBe(0);
});
