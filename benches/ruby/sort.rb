def f
  records, seed = [], 42
  i = 0
  while i < 200000
    seed = seed * 16807 % 2147483647
    records << {key: seed, id: i}
    i += 1
  end
  records.sort_by! { |r| r[:key] }
  puts "#{records[0][:id]} #{records[100000][:id]} #{records[-1][:id]}"
end
f
