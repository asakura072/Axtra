define internal iWIDTH @ax_ipow_iWIDTH(iWIDTH %input, iWIDTH %exponent) alwaysinline {
entry:
  %empty = icmp eq iWIDTH %exponent, 0
  br i1 %empty, label %one, label %loop
one:
  ret iWIDTH 1
loop:
  %base = phi iWIDTH [ %input, %entry ], [ %square, %next ]
  %power = phi iWIDTH [ %exponent, %entry ], [ %remaining, %next ]
  %acc = phi iWIDTH [ 1, %entry ], [ %result, %next ]
  %bit = trunc iWIDTH %power to i1
  %product = mul iWIDTH %acc, %base
  %result = select i1 %bit, iWIDTH %product, iWIDTH %acc
  %remaining = lshr iWIDTH %power, 1
  %done = icmp eq iWIDTH %remaining, 0
  br i1 %done, label %exit, label %next
next:
  %square = mul iWIDTH %base, %base
  br label %loop
exit:
  ret iWIDTH %result
}

