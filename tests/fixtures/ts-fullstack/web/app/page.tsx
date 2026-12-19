import Link from "next/link";

export default function Home() {
  return (
    <main>
      <h1>Shop</h1>
      <Link href="/cart">Your cart</Link>
      <Link href="/login">Sign in</Link>
    </main>
  );
}
