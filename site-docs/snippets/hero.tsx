import { signal, Text, View } from "nsh";
import { asOcrError, TextRecognizer } from "nsh-ocr";

const recognizer = new TextRecognizer();

export function ReadReceipt(props: { path: string }) {
  const result = signal("No text yet");

  async function read() {
    try {
      const recognized = await recognizer.processImage({ path: props.path }, { script: "latin" });
      result.set(recognized.text);
    } catch (error: unknown) {
      result.set(asOcrError(error).code);
    }
  }

  return (
    <View class="gap-3 p-4">
      <Text class="text-foreground">{result()}</Text>
      <Text role="button" onPress={read}>Read text</Text>
    </View>
  );
}
