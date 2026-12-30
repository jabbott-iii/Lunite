def read_rows(text)
  text.split("\n").reject(&:empty?).map { |line| line.split(",", -1) }
end

def column_widths(rows)
  rows.transpose.map { |column| column.map(&:length).max }
end

def table(text)
  rows = read_rows(text)
  widths = column_widths(rows)
  lines = rows.map do |row|
    row.each_with_index.map { |field, i| field.ljust(widths[i]) }.join(" | ").rstrip
  end
  lines.insert(1, widths.map { |width| "-" * width }.join("-+-"))
  lines.join("\n")
end
