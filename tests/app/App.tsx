import { mount, signal, Text, View } from "nsh";
import { asOcrError, TextRecognizer, useOcrsModels, type ImageInput, type RecognizedText } from "nsh-ocr";
import detectionUrl from "./assets/text-detection.onnx?url";
import recognitionUrl from "./assets/text-recognition.onnx?url";
import uprightUrl from "./assets/hello-ocr.png?url";
import rotatedUrl from "./assets/hello-ocr-exif6.jpg?url";

const report = signal("");
const lines: string[] = [];

function note(line: string) {
  lines.push(line);
  report.set(lines.join("\n"));
  console.log(`OCR-E2E ${line}`);
}

async function bytes(url: string): Promise<Uint8Array> {
  return new Uint8Array(await (await fetch(url)).arrayBuffer());
}

function saysHelloOcr(text: RecognizedText) {
  const upper = text.text.toUpperCase();
  if (!upper.includes("HELLO") || !upper.includes("OCR")) throw new Error(`read ${JSON.stringify(text.text)}`);
}

async function check(name: string, run: () => Promise<void>) {
  try {
    await run();
    note(`PASS ${name}`);
  } catch (error: unknown) {
    const code = (error as { code?: string }).code ?? "";
    note(`FAIL ${name}: ${code} ${(error as Error).message}`);
  }
}

async function codeOf(image: ImageInput): Promise<string> {
  try {
    await new TextRecognizer().processImage(image);
    return "no error";
  } catch (error: unknown) {
    return asOcrError(error).code;
  }
}

async function run() {
  try {
    await useOcrsModels(await bytes(detectionUrl), await bytes(recognitionUrl));
  } catch (error: unknown) {
    if (asOcrError(error).code !== "ERR_OCR_NOT_AVAILABLE") note(`FAIL models: ${asOcrError(error).code}`);
  }
  const upright = { encoded: await bytes(uprightUrl) };
  const rotated = { encoded: await bytes(rotatedUrl) };

  await check("languages", async () => {
    const languages = await new TextRecognizer().supportedLanguages();
    note(`INFO languages ${languages.join(",")}`);
    if (!languages.some((language) => language.startsWith("en"))) throw new Error("no English");
  });
  await check("upright", async () => {
    saysHelloOcr(await new TextRecognizer().processImage(upright));
  });
  await check("exif orientation", async () => {
    saysHelloOcr(await new TextRecognizer().processImage(rotated));
  });
  await check("words", async () => {
    const text = await new TextRecognizer().processImage(upright);
    const words = text.blocks[0]?.lines[0]?.elements.map((word) => word.text) ?? [];
    if (words.length !== 2) throw new Error(`words ${JSON.stringify(words)}`);
  });
  await check("fractional timeout", async () => {
    saysHelloOcr(await new TextRecognizer().processImage(upright, { timeoutMs: 90000.5 }));
  });
  await check("missing file", async () => {
    const code = await codeOf({ path: "/nsh-ocr/does-not-exist.png" });
    if (code !== "ERR_OCR_IO_FAILED") throw new Error(code);
  });
  await check("close is per recognizer", async () => {
    await new TextRecognizer().close();
    saysHelloOcr(await new TextRecognizer().processImage(upright));
  });
  note("done");
}

run().catch((error: unknown) => {
  note(`FAIL setup: ${(error as Error).message}`);
  note("done");
});

function App() {
  return (
    <View class="flex-1 gap-2 p-4">
      <Text class="text-foreground">{report()}</Text>
    </View>
  );
}

mount(App);
