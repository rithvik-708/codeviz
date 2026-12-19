import axios from "axios";

const API = process.env.NEXT_PUBLIC_API_URL;

export async function getCart() {
  const res = await fetch(`${API}/api/cart`);
  return res.json();
}

export async function removeItem(id: string) {
  return fetch(`${API}/api/cart/${id}`, { method: "DELETE" });
}

export async function placeOrder(items: string[]) {
  const res = await fetch(`${API}/api/orders`, {
    method: "POST",
    body: JSON.stringify({ items }),
  });
  return res.json();
}

export async function getOrder(id: string) {
  const res = await fetch(`${API}/api/orders/${id}`);
  return res.json();
}

export async function cancelOrder(id: string) {
  return fetch(`${API}/api/orders/${id}`, { method: "DELETE" });
}

export async function login(email: string, password: string) {
  return axios.post("/api/auth/login", { email, password });
}
