#!/usr/bin/perl
use strict;
my $name = "world";
my @list = (1, 2);
print "Hello, $name $list[0]\n" if $name =~ /w(or)ld/;
print <<'END';
literal $text
END
=pod
Documentation
=cut
