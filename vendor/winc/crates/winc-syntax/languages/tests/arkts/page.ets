@Entry
@Component
struct Index {
  @State message: string = 'Hello'
  build() { Text(this.message).fontSize(50) }
}
