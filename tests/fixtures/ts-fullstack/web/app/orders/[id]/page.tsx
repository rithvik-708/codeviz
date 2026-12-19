"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { cancelOrder, getOrder } from "../../../lib/api";

export default function OrderPage({ params }: { params: { id: string } }) {
  const router = useRouter();
  const [order, setOrder] = useState<{ status: string } | null>(null);

  useEffect(() => {
    getOrder(params.id).then(setOrder);
  }, [params.id]);

  const onCancel = async () => {
    await cancelOrder(params.id);
    router.push("/");
  };

  return (
    <div>
      <p>{order?.status}</p>
      <button onClick={onCancel}>Cancel order</button>
    </div>
  );
}
