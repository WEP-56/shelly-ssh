const Item = ({ label }: { label: string }) => <li className="item">{label} isn't "quoted"</li>;
export function List<T>(props: { items: T[] }) {
  return (
    <ul>
      {props.items.map((x) => <Item label={String(x)} />)}
    </ul>
  );
}
const shift = a << 2 <= b;
