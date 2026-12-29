function f() {
  const paths = ["/", "/about", "/orders", "/orders/7", "/login"];
  const fields = /^\S+ [A-Za-z]+ (\S+) (\d+) (\d+) (\d+)ms$/;
  const bytes = new Map();
  let slow = 0;
  for (let i = 0; i < 150000; i++) {
    const line = `10.0.0.${i % 250} GET ${paths[i % 5]} ${i % 50 === 0 ? 500 : 200} ${i % 9000} ${i % 700}ms`;
    const [, path, status, size, time] = fields.exec(line);
    if (status === "200") bytes.set(path, (bytes.get(path) || 0) + Number(size));
    if (Number(time) > 600) slow = slow + 1;
  }
  console.log(bytes.get("/orders"), bytes.get("/login"), slow);
}
f();
