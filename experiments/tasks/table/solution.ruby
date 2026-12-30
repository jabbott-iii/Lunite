def read_fields(line)
  ",#{line}".scan(/,(?:"((?:[^"]|"")*)"|([^,]*))/).map do |quoted, plain|
    quoted ? quoted.gsub('""', '"') : plain
  end
end

def read_rows(text)
  text.split("\n").reject(&:empty?).map { |line| read_fields(line) }
end

def column_widths(rows)
  rows.transpose.map { |column| column.map(&:length).max }
end

def number?(field)
  field.match?(/\A-?\d+(\.\d+)?\z/)
end

def table(text, total = nil)
  header, *rest = read_rows(text)
  right = header.each_index.map { |i| rest.any? && rest.all? { |row| number?(row[i]) } }
  rows = [header, *rest]
  if total
    at = header.index(total)
    last = [""] * header.length
    last[0] = "total"
    last[at] = format("%.2f", rest.sum { |row| row[at].to_f })
    rows << last
  end
  widths = column_widths(rows)
  dashes = widths.map { |width| "-" * width }.join("-+-")
  lines = rows.map do |row|
    cells = row.each_with_index.map do |field, i|
      right[i] ? field.rjust(widths[i]) : field.ljust(widths[i])
    end
    cells.join(" | ").rstrip
  end
  lines.insert(1, dashes)
  lines.insert(-2, dashes) if total
  lines.join("\n")
end
