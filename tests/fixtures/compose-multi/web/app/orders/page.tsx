import { listOrders } from "../../lib/api";

export default async function Orders() {
  const orders = await listOrders();
  return <ul>{orders.map((o: { id: string }) => <li key={o.id}>{o.id}</li>)}</ul>;
}
