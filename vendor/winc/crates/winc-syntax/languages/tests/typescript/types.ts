interface Point { x: number; y: number }
type Maybe<T> = T | undefined;
export abstract class Shape implements Drawable {
  private readonly id: string = `shape-${counter++}`;
  area(): number { return 0 satisfies number; }
}
