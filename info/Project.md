Project - ProcFS

本次操作系统项⽬将扩展操作系统的VFS（虚拟⽂件系统），实现ProcFS及其他相关功能。项⽬报告截⽌与答辩⽇
期为2025年12⽉26⽇14:00，占总成绩的20%。要求2-3⼈⼀组完成（如希望独⽴完成需获得⽼师批准）。
1. 项⽬背景

ProcFS 是⼀种特殊的虚拟⽂件系统。它不实际在磁盘上存储数据，⽽是作为内核与⽤户空间之间的接⼝，以⽂件
和⽬录的层次结构形式动态展示内核及进程的运⾏状态信息（如CPU信息、内存使⽤情况、进程列表等）。⽤户通
过读取ProcFS中的"⽂件"可以实时获取系统状态，⽽写⼊某些特定"⽂件"甚⾄可以动态调整内核参数。
在典型的 Linux 系统中，/proc  ⽬录下包含但不限于以下内容：
系统级信息：
/proc/cpuinfo ： CPU 的型号、核⼼数、频率等信息。
/proc/meminfo ： 系统的物理内存和交换空间的使⽤情况。
/proc/version ： 内核版本信息。
/proc/uptime ： 系统的运⾏时间和空闲时间。
进程级信息（每个进程⼀个⽬录，⽬录名为进程ID-PID）：
/proc/[pid]/status ： 进程的状态信息（如名称、状态、PID、PPID、内存使⽤等）。
/proc/[pid]/stat ： 进程的详细状态和资源统计信息，以单个空格分隔的字段呈现。
/proc/[pid]/cmdline ： 启动该进程的命令⾏参数。
/proc/[pid]/cwd ： 指向进程当前⼯作⽬录的符号链接。
2. 项⽬需求与评分

本项⽬要求扩展VFS，实现系统调⽤及ProcFS的基础功能（必做，占80%）和进阶功能（选做其⼀，占20%）。具
体内容如下：
2.1 基础功能

2.1.1 ProcFS基础

分值：10分
ProcFS的基础功能与RamFS类似，但不同于RamFS使⽤内存作为数据存储介质，ProcFS返回固定值或根据请求动
态⽣成系统信息。以/proc/version 为例，该⽂件返回当前系统版本信息。下图展示了cat /proc/version 与
cat /proc/meminfo 的示例输出：

要求：参考RamFS的实现⽅式，实现基础的ProcFS，⽀持/proc/version 与/proc/meminfo ⽂件。禁⽌在系统调
⽤层直接进⾏路径匹配，⽽应像RamFS⼀样实现相关trait并注册到系统中。meminfo⽂件只需输出两个关键字
段：MemTotal 和MemAvailable 。
提示：可在RamFS中限制对/proc 路径的访问指向ProcFS实例（启动时注册到静态变量）；内存可⽤量计算可参
考osdk-frame-allocator库。
2.1.2 getdents64与newfstatat系统调⽤

分值：30分
（15分） getdents64系统调⽤⽤于获取指定⽬录下的所有条⽬，是ls 等命令的基础。下图展示了在典型系统中执
⾏ls /proc 的部分输出：

要求：实现getdents64系统调⽤，确保其输出能动态反映已实现的ProcFS内容。例如，在实现self和进程ID⽬录功
能后，getdents64应能正确列出这些条⽬。
（15分）newfstatat系统调⽤⽤于获取⽂件的metadata，如/proc/version 的stat为：
2.1.3 进程⽬录

分值：40分
本部分要求实现进程相关的虚拟⽂件，具体包括：
1. /proc/self/environ与/proc/[pid]/environ（8分）：输出当前进程的环境变量，各变量以null字符分隔
2. /proc/self/cmdline与/proc/[pid]/cmdline（7分）：输出启动当前进程的完整命令⾏参数，参数间以null
字符分隔
3. /proc/self/fd/与/proc/[pid]/fd/（15分）：
实现⽂件描述符⽬录的虚拟⽂件系统
⽀持显示标准⽂件描述符
每个⽂件描述符应指向其打开的⽂件或设备
4. /proc/self/status与/proc/[pid]/status（10分）：输出进程状态信息的关键字段，⾄少包含：进程名
称、状态、PID、PPID、程序占⽤的内存
  File: /proc/version
  Size: 0               Blocks: 0          IO Block: 1024   regular empty file
Device: 18h/24d Inode: 4026532044  Links: 1
Access: (0444/-r--r--r--)  Uid: (    0/    root)   Gid: (    0/    root)
Access: 2025-09-29 14:02:52.921137423 +0800
Modify: 2025-09-29 14:02:52.921137423 +0800
Change: 2025-09-29 14:02:52.921137423 +0800
 Birth: -

实现要求：所有功能需通过VFS接⼝实现，不得硬编码路径处理。应建⽴完整的进程⽬录结构，⽀持动态的进程ID
⽬录⽣成。
2.2 进阶功能

分值：20分
请从以下选项中选择其⼀实现（实现部分也能拿分）：
1. 系统输⼊设备信息（/proc/bus/input/devices）：显示系统输⼊设备信息，要求在QEMU启动时配置virtio-
input等设备（2个及以上），在识别设备后，在该⽂件中有信息输出。
2. 进程内存映射（/proc/[pid]/maps + /proc/[pid]/smaps）：显示进程的内存区域映射信息，包括地址范
围、权限、偏移量、设备号、inode和路径名等。
3. 系统参数配置（/proc/sys/kernel/）：实现部分内核参数的动态配置，评分依据于实现数量和难度（⽐如，
实现系统的另⼀个模块后，在ProcFS加上对应的参数配置，另⼀模块也会计⼊实现难度），只实现了
如/proc/version 这类固定输出的内容不代表得分⾼
4. 栈回溯（/proc/[pid]/stack）：栈回溯与符号解析，打印内核栈的函数调⽤链
注意：ProcFS的更多功能依赖于操作系统其他模块的实现，⽐如设备驱动总线、softirqs、cgroups等。如对操作
系统其他模块有特别兴趣且与ProcFS相关，可与助教讨论后作为替代⽅案。
3. 提交要求

本次项⽬将会使⽤GitHub Classroom作为代码仓库（邀请链接：https://classroom.github.com/a/710fdEeL），
⽅便进⾏代码整合，除此之外，还需以⼩组为单位，在bb上提交项⽬报告，在课程最后会有项⽬演示。
注意：请学习如何在多⼈协作中使⽤git来提交代码，不然会遇到版本极其混乱的问题，尤其是git rebase指令，参
考链接：about git、about git rebase、using git rebase on the command line
3.1 项⽬报告

项⽬报告需以PDF格式提交，建议⽤中⽂撰写。报告内容应包括项⽬概述、架构设计、功能实现、测试验证四个主
要部分：
1. 项⽬概述需说明项⽬纵览与⼩组分⼯；
2. 架构设计应包含ProcFS整体架构（建议画个图，更清晰）和关键数据结构；
3. 功能实现部分要详细描述得分点的技术细节；
4. 测试验证需展示⽤户态程序代码、测试流程与结果截图；
3.2 项⽬答辩

项⽬答辩安排在2025年12⽉26⽇的实验课进⾏，每组10～12分钟展示时间。建议提前准备演示脚本并测试演示环
境。
4. 参考资料

1. ProcFS介绍与完整列表：Linux内核⽂档，Linux manual。
2. 代码质量与注释，⼀些材料：Rust命名规范，《编写可读代码的艺术》
