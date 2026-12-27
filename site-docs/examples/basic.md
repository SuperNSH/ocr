---
title: Recognize Screen
summary: A screen that reads a generated image and shows the text or the error code.
---

## Complete screen

```tsx
import { mount, signal, Text, View } from "nsh";
import { asOcrError, TextRecognizer, type RgbaImage } from "nsh-ocr";

const recognizer = new TextRecognizer();
const result = signal("Not checked yet");

const blank: RgbaImage = { width: 64, height: 64, data: new Uint8Array(64 * 64 * 4).fill(255) };

async function recognize() {
  result.set("Recognizing");
  try {
    const recognized = await recognizer.processImage(blank, { timeoutMs: 10_000 });
    result.set(recognized.text || "(no text found)");
  } catch (error: unknown) {
    result.set(asOcrError(error).code);
  }
}

function App() {
  return (
    <View class="flex-1 gap-4 p-4">
      <Text class="text-foreground">{result()}</Text>
      <Text role="button" onPress={recognize}>Recognize</Text>
    </View>
  );
}

mount(App);
```

On Linux and web, [load the models](/ocr/latest/docs/guides/platform-setup/) first. The [demo app](https://github.com/SuperNSH/ocr/blob/master/examples/demo/App.tsx) draws a bitmap with real text in it, and the [Rust app](https://github.com/SuperNSH/ocr/blob/master/examples/rust-app/src/lib.rs) is the Rust version.
