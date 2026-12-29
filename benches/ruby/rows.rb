def f
  names = ["Ada", "Grace", "Alan", "Edsger", "Barbara"]
  rows = []
  i = 0
  while i < 200000
    rows << "#{i},#{names[i % 5]},#{format("%.2f", i / 8.0)},#{i % 3 == 0 ? "yes" : "no"}"
    i += 1
  end
  text = rows.join("\n")
  puts "#{text.length} #{text[-20..].upcase}"
end
f
