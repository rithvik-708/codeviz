export default async function OrderPage({ params }: { params: { id: string } }) {
  const res = await fetch(`/api/orders/${params.id}`);
  return <pre>{JSON.stringify(await res.json())}</pre>;
}
