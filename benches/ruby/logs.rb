def f
  paths = ["/", "/about", "/orders", "/orders/7", "/login"]
  bytes, slow = {}, 0
  i = 0
  while i < 150000
    line = "10.0.0.#{i % 250} GET #{paths[i % 5]} #{i % 50 == 0 ? 500 : 200} #{i % 9000} #{i % 700}ms"
    path, status, size, time = line.match(/^\S+ [A-Za-z]+ (\S+) (\d+) (\d+) (\d+)ms$/).captures
    bytes[path] = (bytes[path] || 0) + size.to_i if status == "200"
    slow = slow + 1 if time.to_i > 600
    i += 1
  end
  puts "#{bytes["/orders"]} #{bytes["/login"]} #{slow}"
end
f
