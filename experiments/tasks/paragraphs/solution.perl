use strict;
use warnings;

sub paragraphs {
    my ($text, $width) = @_;
    my @result;
    for my $paragraph (split /\n{2,}/, $text =~ s/^\n+//r) {
        my $indent = $paragraph =~ /^- / ? "  " : "";
        my @lines;
        my $line = "";
        for my $word (split " ", $paragraph) {
            if ($line eq "") {
                $line = $word;
            } elsif (length($line) + 1 + length($word) <= $width) {
                $line .= " $word";
            } else {
                push @lines, $line;
                $line = $indent . $word;
            }
        }
        push @lines, $line;
        push @result, join("\n", @lines);
    }
    return join "\n\n", @result;
}
