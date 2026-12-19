"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { getCart, placeOrder } from "../../lib/api";
import { CartItem } from "../../components/CartItem";

export default function CartPage() {
  const router = useRouter();
  const [items, setItems] = useState<string[]>([]);

  useEffect(() => {
    getCart().then((cart) => setItems(cart.items));
  }, []);

  async function handleCheckout() {
    const order = await placeOrder(items);
    router.push(`/orders/${order.id}`);
  }

  return (
    <section>
      {items.map((id) => (
        <CartItem key={id} id={id} />
      ))}
      <button onClick={handleCheckout}>Checkout</button>
    </section>
  );
}
