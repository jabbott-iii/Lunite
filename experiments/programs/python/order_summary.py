def summarize(orders, prices):
    totals = {}
    for i, order in enumerate(orders):
        if order.get("customer") is None:
            raise ValueError(f"order {i} has no customer")
        total = 0
        for item, quantity in order["items"].items():
            if item not in prices:
                raise ValueError(f"order {i}: unknown item '{item}'")
            total += prices[item] * quantity
        if total > 100:
            total *= 0.9
        totals[order["customer"]] = totals.get(order["customer"], 0) + total
    return totals

prices = {"pen": 2, "desk": 150, "lamp": 30}
totals = summarize([
    {"customer": "ann", "items": {"pen": 10, "lamp": 1}},
    {"customer": "bob", "items": {"desk": 1}},
    {"customer": "ann", "items": {"pen": 1}},
], prices)
print(totals["ann"], totals["bob"])
try:
    summarize([{"customer": "eve", "items": {"sofa": 1}}], prices)
except ValueError as error:
    print(False, error)
