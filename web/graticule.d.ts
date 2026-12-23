export type ScopeKind = 'waveform' | 'parade' | 'vectorscope' | 'histogram';
export type Luma = 'bt709' | 'bt601' | 'bt2020';

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * A 0-1 RGB color's place on the vectorscope, as cells of 256 from the top
 * left: Cb across, Cr up, neutral at 128.
 */
export declare function vectorscopeCell(rgb: readonly [number, number, number], luma?: Luma, gain?: number): [number, number];

/**
 * Draws the graticule of a `kind` of scope over the scope drawn in `box`;
 * the vectorscope's box is square. `luma` (BT.709) and `gain` (1) are the
 * ones the scope was computed with. The context's state is left as it was.
 */
export declare function drawGraticule(
  ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D,
  kind: ScopeKind,
  box: Box,
  options?: { luma?: Luma; gain?: number },
): void;
