import json

print(json.dumps({"name": "Ada", "tags": ["x", "y"], "age": 36, "ok": True}, sort_keys=True, separators=(",", ":")))
