const API = process.env.NEXT_PUBLIC_API_URL;

export async function listOrders() {
  const res = await fetch(`${API}/api/orders`);
  return res.json();
}

export async function createOrder(body: unknown) {
  return fetch(`${API}/api/orders`, { method: "POST", body: JSON.stringify(body) });
}
