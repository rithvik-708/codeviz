"use client";

import { removeItem } from "../lib/api";

export function CartItem({ id }: { id: string }) {
  return (
    <div>
      <span>{id}</span>
      <button onClick={() => removeItem(id)}>Remove</button>
    </div>
  );
}
