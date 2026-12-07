export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface Point {
  x: number;
  y: number;
}

export interface RecognizedText {
  text: string;
  blocks: TextBlock[];
}

export interface TextBlock {
  text: string;
  lines: TextLine[];
  boundingBox: Rect;
  languages: string[];
  cornerPoints: Point[];
}

export interface TextLine {
  text: string;
  elements: TextElement[];
  boundingBox: Rect;
  languages: string[];
  cornerPoints: Point[];
  confidence: number | null;
  angle: number | null;
}

export interface TextElement {
  text: string;
  symbols: TextSymbol[];
  boundingBox: Rect;
  languages: string[];
  cornerPoints: Point[];
  confidence: number | null;
  angle: number | null;
}

export interface TextSymbol {
  text: string;
  boundingBox: Rect;
  languages: string[];
  cornerPoints: Point[];
  confidence: number | null;
  angle: number | null;
}
